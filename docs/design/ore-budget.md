# The ore budget: what Terra and Luna must hold, and where

> **Stale amounts (2026-11-30, ADR 0301).** The demand below was estimated for the longer game: tiers LV to
> Exotic and a megaproject an age. The game is now four ages (ADR 0482) and no
> megaprojects, so every amount is too high and the tier names are history. The method (stock = demand x
> players x slack, the generator places to the budget, a test sums the recipes) still holds; the numbers are
> redone from the recipes once the first machines exist.

- **Status:** design proposal, 2026-11-10. It answers `progression.md`'s open question "which ores sit
  where and how much". **Every number is a first estimate** made before any recipe exists; the method and
  the checks are the lasting part. The numbers move into `data/budget.toml` and are tuned there.
- Used by: `worldgen.md` stage 10 (ore), `worldgen-plan.md` W4.

## The method
1. **Demand per ape, per age:** ingots of each metal a single player needs to finish the age, megaproject
   included. Estimated below; later computed from the recipes by a test (`crafting.md`).
2. **Stock = demand x players x slack.** A world is for up to 4 apes, and people waste, choose and build
   for beauty. Early metals get 12 times one ape's need; late ones 6 times, so recycling and Luna matter
   by the end (ADR 0008: late game needs recycling).
3. **The generator places to the budget.** Stage 10 does not roll dice per rock; it puts down bodies in
   the right geology until each mineral's stock and each distance rule below is met. A seed that cannot
   meet them is rejected when the world is made. So every world can be finished, and none is flooded.
4. **A report per seed** lists, per mineral: total stock, number of bodies, nearest body to the spawn,
   depth range. A test asserts it against the budget file. The developer reads it for the default seed.

## Units (*proposal*)
- A block is 0.125 m³. **A block of metal is 8 ingots.**
- **Grade** is ingots per ore block smelted by hand: poor 1, normal 2, rich 3. Grade falls off toward a
  body's edge, so the middle is worth finding.
- **Processing multiplies it** (progression: "two to three times the metal from the same finite ore"):
  by hand x1, crushed first (starter) x1.5, washed and spun (MV ore line) x2.5, chemistry (EV) x3 and the
  by-products. The same body lasts three times as long for a factory as for an ape with a fire.

## Demand per ape (cumulative ingots; a guess to be replaced by the recipes)

| | Starter | LV | MV | HV | EV | planet stock (x slack) |
|---|---|---|---|---|---|---|
| copper | 400 | 2,900 | 11,000 | 41,000 | 81,000 | 1,000,000 |
| tin | 60 | 360 | 1,400 | 4,400 | 4,400 | 53,000 |
| iron (as iron, then steel) | 300 | 3,300 | 43,000 | 103,000 | 203,000 | 2,400,000 |
| lead | – | 500 | 1,500 | 4,000 | 8,000 | 96,000 |
| aluminium | – | – | 3,000 | 33,000 | 93,000 | 560,000 |
| gold, silver | – | – | 100 | 600 | 2,000 | 12,000 |
| uranium | – | – | – | – | 500 | 3,000 |
| coal (blocks) | – | 5,000 | 35,000 | 95,000 | 95,000 | 1,100,000 |

Where the big numbers come from: the ring railway is 26.7 km of track at about one steel ingot a metre;
the planet grid is the same distance in cable, three lines of it; HV's solar fields and EV's launcher are
aluminium and steel by the thousand.

## What that is in the ground (at 3 ingots a block: normal ore, crushed first)

| Mineral | Ore blocks | As bodies (*proposal*) |
|---|---|---|
| copper | 390,000 | 160 stream gravels of 300; 48 green-stained caps of 1,500; 6 deep bodies of 45,000 (more and smaller at the ground since 2026-12-12: an hour's walk found none) |
| tin | 24,000 | 40 veins of 600 in the shields, arcs, folded belts, basins and rifts (any rock), each with a gravel below it where a stream runs (2026-12-18: 12 of 1,500 in granite left some spawns 2 to 3 km from any) |
| iron | 790,000 | 60 bog beds of 500 in the wet and the grassy biomes (2026-12-18: 30, in wet ones only); 4 banded layers of 190,000 (3 m thick, 90 m square) |
| coal | 1,500,000 | 50 seams of 30,000 in the basins, folded belts and rifts, any rock (2026-12-18: 10 seams of 110,000 in the basins' shale) |
| aluminium (bauxite) | 300,000 | 50 surface blankets of 6,000 in the warm and the temperate biomes (2026-12-18: 4 of 47,500, tropics only) |
| lead, zinc, silver | 40,000 | 40 pockets of 1,000 in limestone (2026-12-18: 20 of 1,750) |
| gold | 9,000 | 60 quartz veins of 150 in the folded belts, shields, arcs and basins, 20 to 100 m down, and their gravels (2026-12-18: 8 of 500 in the folded belts, 40 to 150 m) |
| uranium | 2,700 | 8 bodies of 333 in the shields' granite (2026-12-18: 3) |
| fluorite | 16,000 | 80 hydrothermal veins of 200 in any rock of the land's provinces, 15 to 80 m down: the smelter's cryolite, one for every 32 aluminium ingots ([draft] 2026-12-18) |
| diamond | 480 | 8 small bodies of 60 in the mantle's ringwoodite, 560 to 900 m down, only where the pressure is 36 to 56 MPa and the rock under 110 C: under the cold old shields and basins, never under rifts and arcs; mantle worlds only (ADR 0158, a draft: no recipe or use yet) |
| oil | 96,000 | 12 fields of 8,000 blocks of oil-bearing limestone, a lens 3 m thick under a basin's shale on a fold's crest, some 40 to 120 m down; a block holds a quarter bucket of crude, so some 24,000 buckets on the 4 km planet (a draft: the oil derrick drains it) |

All of it together covers well under 1 % of Terra's 102 km² of land. Ore is rare by area and generous by
amount: finding a body is an event, and one body feeds a factory for hours. That is what makes the signs
(gravels, stains, plants) and later the survey satellite worth having.

## Where, from the spawn
The spawn is scored for the first three rows (`worldgen.md` stage 11). A face is 6.7 km across.

From generation 2 (the developer, 2026-11-18; ADR 0160-generation-number-and-arc-basalt) only copper is placed
for where the spawn is: copper gravel under 150 m and a deep copper body 1 to 3 km out keep their rings
(`near`). Tin, bog iron, banded iron, coal and lead lie where their provinces, hosts, biomes and depth put them,
like every other body (their rings are `near_before_2` in `data/minerals.toml`, kept by worlds of generation 0
and 1 only); so do the caves and every other thing generated. The distances below for those five are what the
rings gave; at generation 2 they are what a seed happens to give (seed 1, 4 km planet: tin 959 m, bog iron 309,
banded iron 4,451, coal 1,672, lead 206).

Since 2026-12-18 (the developer: "every ore and cave and biome ... is purely completely random", only copper loosely
near) nothing is kept off the spawn either: no ore keep-out, no cave keep-out; copper gravel's ring under 150 m
is the one rule left. So that no one is stuck looking for an ore in a playtest, the kinds the ages need were made
commoner and less choosy, real geology exaggerated (tin and coal in any rock of their provinces, bog iron and
bauxite under more climates, gold also in shields, arcs and basins and shallower, more and smaller bodies).
`technoape-server report=1`, bodies and the nearest one's distance from the spawn, before -> after (before: main's
data with 6 fluorite veins and the keep-outs; the 8 km planet has four times the 4 km one's bodies):

| kind | 8 km 1 | 8 km 2 | 8 km 344448200 | 8 km 42 | 4 km 1 | 4 km 1337 | 4 km 42 | 4 km 7 |
|---|---|---|---|---|---|---|---|---|
| tin vein | 48, 1,428 m -> 160, 976 m | 48, 3,318 m -> 160, 1,458 m | 48, 959 m -> 160, 831 m | 48, 1,482 m -> 160, 1,482 m | 12, 527 m -> 40, 762 m | 12, 465 m -> 40, 1,158 m | 12, 2,560 m -> 40, 470 m | 12, 2,893 m -> 40, 970 m |
| bog iron | 120, 1,425 m -> 240, 367 m | 120, 4,489 m -> 240, 300 m | 120, 246 m -> 240, 677 m | 120, 271 m -> 240, 713 m | 30, 954 m -> 60, 251 m | 30, 802 m -> 60, 802 m | 30, 184 m -> 60, 184 m | 30, 1,528 m -> 60, 1,240 m |
| banded iron | 16, 6,140 m -> 16, 2,894 m | 16, 2,156 m -> 16, 2,156 m | 16, 1,804 m -> 16, 1,804 m | 16, 3,439 m -> 16, 2,501 m | 4, 5,675 m -> 4, 1,281 m | 4, 1,447 m -> 4, 1,447 m | 4, 10,284 m -> 4, 1,399 m | 4, 7,896 m -> 4, 7,372 m |
| coal seam | 40, 3,375 m -> 200, 324 m | 40, 222 m -> 200, 794 m | 40, 881 m -> 200, 424 m | 40, 322 m -> 200, 993 m | 10, 3,011 m -> 50, 953 m | 10, 3,044 m -> 50, 1,105 m | 10, 1,507 m -> 50, 999 m | 10, 1,156 m -> 50, 1,015 m |
| bauxite | 16, 2,257 m -> 200, 1,396 m | 16, 1,686 m -> 200, 13 m | 16, 3,508 m -> 200, 322 m | 16, 3,056 m -> 200, 293 m | 4, 4,850 m -> 50, 302 m | 4, 1,399 m -> 50, 243 m | 4, 1,419 m -> 50, 650 m | 4, 7,138 m -> 50, 1,726 m |
| lead pocket | 80, 756 m -> 160, 354 m | 80, 157 m -> 160, 157 m | 80, 248 m -> 160, 248 m | 80, 398 m -> 160, 364 m | 20, 867 m -> 40, 867 m | 20, 1,056 m -> 40, 1,149 m | 20, 1,322 m -> 40, 964 m | 20, 772 m -> 40, 772 m |
| gold vein | 32, 3,035 m -> 240, 327 m | 32, 2,799 m -> 240, 322 m | 32, 1,787 m -> 240, 596 m | 32, 1,350 m -> 240, 988 m | 8, 4,302 m -> 60, 1,346 m | 8, 4,817 m -> 60, 707 m | 8, 2,165 m -> 60, 925 m | 8, 1,997 m -> 60, 1,472 m |
| uranium | 12, 5,499 m -> 32, 4,395 m | 12, 2,921 m -> 32, 1,964 m | 12, 6,714 m -> 32, 5,374 m | 12, 12,393 m -> 32, 2,256 m | 3, 4,234 m -> 8, 281 m | 3, 5,382 m -> 8, 440 m | 3, 2,815 m -> 8, 1,686 m | 3, 5,556 m -> 8, 5,556 m |
| fluorite vein | 24, 2,050 m -> 320, 391 m | 24, 2,180 m -> 320, 251 m | 24, 1,854 m -> 320, 736 m | 24, 1,621 m -> 320, 629 m | 6, 5,730 m -> 80, 343 m | 6, 2,395 m -> 80, 604 m | 6, 2,445 m -> 80, 490 m | 6, 6,064 m -> 80, 1,072 m |

Every kind up to the chips now lies within about 1.5 km on every seed but these: banded iron (by design the
railway's reason; bog iron is the near iron, 184 to 1,240 m), uranium (the EV age, 1.7 to 5.6 km), bauxite on
the 4 km planet's seed 7 (1,726 m; the 8 km planet's within 1,396 m) and the deep copper and caps (their own
rings and rules; copper gravel lies 45 to 153 m out on every seed). `ore::tests::every_world_gets_its_fluorite`
checks the needed kinds land on three seeds of a small planet.

| Need | Distance | Depth | Why there |
|---|---|---|---|
| clay, sand, flint, wood, fresh water | under 100 m | surface | the first ten minutes |
| copper gravel | under 150 m | stream bed | copper in the first hour |
| bog iron | under 500 m | wetland surface | iron by the end of the starter |
| tin vein and gravel | 800 to 1,500 m | surface to 6 m | "a walk away, not at your door": the first journey |
| limestone, coal | under 1.5 km | surface to 20 m | LV: flux, steel, the first steam plant |
| a deep copper body, lead | 1 to 3 km | 10 to 60 m | LV and MV: needs a mine, pays for a cart track |
| banded iron | another plate, over 3 km | 20 to 80 m | MV: the reason for the railway |
| bauxite | hot wet lowland, usually another face | surface | MV and HV: follows climate, not rock |
| gold, uranium, graphite | far, in the folded belts and old shields | 40 to 150 m | HV and EV |

Depth follows the tools: hands and stone to a few metres, a shaft mine to 20 m, the MV drill to 60 m, HV
and later to the bottom of the crust (which is why `worldgen.md` proposes 192 m of it).

## Running out
- A stream gravel lasts one ape about an hour; a green cap, an evening; a deep body, a tier.
- The first body near the spawn is sized to run out in the steam age. Moving on is part of the game
  (pillar 3), and the railway megaproject is the answer to it.
- The ledger (`world-data.md`) holds what is left per body; the survey satellite (EV) shows it.

## Luna
- **Luna grows to about 1 km in radius** (ADR 0027; it was 177 m): 14 km² of surface and 40 billion
  blocks, room for maria, crater fields and a moon base's mining.
- Its stock follows the same method from IV's and the exotic age's demand: titanium
  (ilmenite), aluminium (anorthite), platinum metals, thorium and rare earths, helium-3 as a thin grade
  through the dust (so it is mined by area, not by vein), ice.
- The moon base's rule ("sends a set tonnage of ore to the planet") is set as a share of Luna's stock.

## Checks
- The budget file's schema test; the per-seed report against it (W4).
- A soak where a bot digs one small body out: the ledger for that mineral reaches the report's number
  minus the body, exactly.
- Once recipes exist: a test sums every machine's and megaproject's cost per age from the data and fails
  when it drifts more than a set share from this file's demand row.
