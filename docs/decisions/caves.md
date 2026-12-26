# Caves

Caves by rock and formation: the old worms, lava tubes, fissures, karst, the rules every cave obeys, and Luna's
caves. What holds today. Numbers in brackets are the ADRs (`archive/NNNN-*.md`) a decision came from; INDEX.md lists
every number. Generation numbers: `rock-minerals-and-ore.md`.

## The developer's calls
- "Realistic lava tubes and caves, all depending on rock and formation", in a game that is "a nice combination of a
  crafting game and realism": real-world logic decides where a cave is and why, and a cave is something a player
  finds, enters and uses. [0159]
- "Basalt and tubes": the arcs get basalt flows so lava tubes are not only a coastal rift's. [0160]
- Nothing placed for where the spawn is except copper: caves too. A tube within 1.2 km of the spawn was dropped as a
  target. [0160] Nor kept off it (2026-12-18): "every ore and cave and biome ... is purely completely random"; see
  rock-minerals-and-ore.md, [draft] Nothing keeps off the spawn.
- Karst is the next kind after tubes and fissures. [0161]
- The kinds' numbers are drafts for the developer. Open data calls: more tubes (a basalt flow layer higher on the arcs
  or flows favouring high ground, higher arcs in the bake), the median tube length (51 m against 150 asked), deeper
  karst (a table toward the nearest valley floor rather than six tenths of the height, or thicker limestone). They
  change what is generated, so they wait. [0159, 0160, 0161]

## Rules every cave obeys
- A cave is balls of air (`world::Cave`: face, (i, j, layer), radius, plus `h` half height in layers, `floor` the
  flat cut that far under its middle, `kind`; a plain ball's `h` and `floor` are `r`), made once when a planet loads
  (`caves::make`, from the map and the seed) and asked by every reader through `Body::col_caves` (the mesher's
  `generate`, `generated_under`, physics, `Solid::gaps` for water, the ore ledger, `ore_at`) through `Cave::span`: one
  formula; a plain ball's span is the old one to the bit. Balls are bucketed by chunk footprint (`cave_tiles`, 32
  columns a tile). Coarse chunks (level > 0) show no caves. Made from the seed in a fixed order, so chunk order
  cannot matter. No plant stands on a cave's open mouth. [0063, 0159, 0160, 0161]
- **Off limits:** seams (12 columns; a cave stays inside its face), the sea (no ball where the ground is under 3 m + its radius over the sea; a round tube uses its
  radius, the older tube its height), and water: no cell under or beside (the eight columns round) a column with
  generated water over its ground (sea, lake, river: `water_at`); no opening where water stands. [0063, 0159, 0160]
- **The host rule** (the kinds of `data/caves.toml`): every ball is checked before it is kept: every cell it hollows
  under the ground (`caves::cells`) must be, as generated without the cave, one of the kind's hosts: rock by
  `Body::rock` under the 4 m soil band (the band is the biome's ground, not rock), in a column of one of its
  provinces. Only an opening (a skylight shaft, a trench, an open slot, a sinkhole) may cut the band, and only in the
  columns where it breaks the ground; so tube roofs and blind fissure tops lie at least 4.5 m down. A tube ends at the
  first ball that fails; a fissure leaves that ball out and goes on. [0159]
- Ore is placed after caves, so a cave cell is never ore. [0159]
- No plant stands where its crown would hang over an open mouth (generation 2 on; `Body::candidate_of` asks every
  column of the crown's square, first the cave tiles under it, one lookup a tile, `col_caves` only where a tile
  holds a cave). [0160, 0161]
- At most 16 kinds (a kind's seed keeps 4 bits); a kind shorter than 40 balls' length is refused at load. [0159]
- The walks compound `atan2`, `sin` and `cos` over hundreds of steps; they use `engine::same`'s, so Windows and Linux carve the
  same caves on one map (`bake-and-landforms.md`, "The same world on every system"). [0159, 0063, draft 2026-12-23]
- Not done: tubes, fissures and karst across face seams; caves at coarse levels; walls between karst and other kinds
  are not held to 3 m (they never share a cell); the crater cut into a skylight heap's top by neighbouring balls;
  skylight rubble as a placed `basalt rubble` block. [0159, 0160, 0161]

## `data/caves.toml`
One row a kind (loader, checks and a test in `caves.rs`): `name`, `shape` (`tube` | `fissure` | `karst`), `hosts`
(rock names some province of `data/rocks.toml` is made of), `provinces`, `generations = [least, most]`, `depth`
[least, most] metres under the ground (roof, floor), `spacing` (a candidate start every so many columns) and `chance`,
`width`, `height`, `length` [least, most]; a tube's `skylight` (metres between), `trench` (chance an opening is a
fallen-in stretch), `branch` (per 100 m), `slope` (least fall a metre); a fissure's `open` (share open at the
surface); a karst's `skylight`, `branch`, `hall`, `hall_height`, `sinkhole`, `shaft` (and no `trench`, `slope` or
`open`). An unknown rock or province, a window out of order or past the crust's 192 m, a height that does not fit its
window, a field of another shape are refused with the row's name. A row's place in the file seeds it: rows are
appended, an old row is given an end in `generations`, never changed. [0159, 0160, 0161]

## Which worlds
- The kinds run on a planet with the mantle (`Body.mantle > 0`, generation 1 and on) and, from generation 4, on another
  body whose provinces a row names and which has no mantle (Luna). Old saves, `mantle=0`, small planets generate as
  before. ADR 0063's tube worm is not made on a mantle world; its limestone worm is not made where karst replaces it
  (generation 3 on a mantle planet; a small planet without the mantle keeps it). [0159, 0161, 0166]
- ADR 0063's worms (the provinces' `caves` key) are the home's only. Gates in `caves::make`: worms
  `b.gen < 3 || b.mantle == 0`, the kinds `b.mantle > 0` on the home and without a mantle on another body. [0165,
  0166]

## The old worms (generation 0, and the limestone worm up to generation 2)
- Limestone systems that hold to the water table (six tenths of the height over the sea smoothed over 40 m, at least
  3 m under the ground) and end where the limestone does; lava tubes 3 to 6 m under basalt ground, downhill, with
  skylights. Kept off seams (12 columns) and the sea (3 m of land). Which rock a worm is in is asked at
  its ball's middle only. Kept in code unchanged. [0063, 0159]

## Lava tubes (basalt; rift and volcanic arc)
- The generation-1 row (`generations = [1, 1]`): a chain of balls a metre apart, each stretched to the tube's height
  and cut flat a third of the way down (an arched roof over a flat floor). One start per 48 x 48 columns of rift or
  arc, 80 %; 3-8 m wide, 2.5-5 m tall, roof 4.5-6.5 m down, 150-700 m; a skylight about every 200 m, 20 % trenches.
  The walk: a metre a step, heading turned at most 0.1 rad a metre toward the ground's fall (read 4 m either side)
  with a slow winding; the floor never rises downhill; it ends where the fall drops under `slope`, the host or province
  ends, the ground rises past the depth window, near the sea, water, a seam; shorter than 40 m is not
  made. Openings: the first within 0.3 to 0.8 of `skylight`, then every 0.7 to 1.3 of it (one at least); a shaft of
  balls 3 to 5 m long, or with chance `trench` a fallen-in stretch of 20 to 50 m; under each the floor is left in a
  heap up to 0.45 of the height, falling off over its radius + 3 m. Branches with chance `branch` per 100 m, two deep.
  [0159] Kept for generation 1 only. [0160]
- **Round lava tubes** (generation 2 on; row `generations = [2, 255]`, walked by `caves::round_tube`): a chain of
  round balls a metre apart (`h = r`), each cut flat a third of its radius under its middle: a flat floor, an arch
  over it, two thirds of the width tall. Width drawn per tube (4 to 7 m), waving by 12 % over some 250 m. A start in
  the host first climbs the ground's slope (read 16 m either side) while it and a width out each way are basalt at
  the tube's depth, then downhill as above (least slope 0.008), roof 4.5 to 6 m down, turning off water seen 10 m
  ahead. A round tube ends where it would come within 3 m (wall to wall) of another; a branch (0.3 per 100 m after
  its first 25 m) leaves at 0.6 to 1 rad, bends on to its side over its first 80 m and is let near its parent for 25 m
  only. Skylights as above, the shaft at least 2.3 m in radius (at least 3 x 3 columns open at the ground). [0160]
- Seed 1, 4 km planet: generation 1 had 7 tubes (762 m); generation 2 has 98 tubes, 5,543 m, median 51 m, nearest
  2,012 m from the spawn (arcs lie low; most end at the coast). [0160]

## Fissures (granite, gneiss, schist, quartzite, andesite, basalt, gabbro; every land province)
Faults and joints open along contacts between rock bodies; in hard rock a crack stays open, in soft sediment it
closes. One start per 256 x 256 columns, 70 %, on a border within 24 m. The walk follows the nearest border between
map provinces half a metre a step, at most 0.5 m a step toward the border found across its heading (scanned 10 m
either side); a slot 1 to 2 m wide (r at least 0.6), 10 to 60 m tall (waving slowly, never under the least), its top 2
to 5 m under the ground, 80-300 m long; with chance `open` (35 %) a stretch of 10 to 40 m rises through the ground
(ramping over 5 m), where no water stands. It ends where the border is lost, near the sea or a seam. Row
generations 1 and on. Seed 1, 4 km planet: 122 fissures, 11,282 m, 22 open stretches, 272,502 open cells (the same at
generations 1 and 2). [0159, 0160]

## Karst (limestone; the basin; generation 3 on)
Real karst: water made acid by the soil dissolves limestone along joints and bedding down to the water table. Dry
only: underground lakes, rivers and springs are the next run (the water model is not touched). Only `limestone` is a
host (marble karst left for later). [0161]
```toml
name = "karst"; shape = "karst"; hosts = ["limestone"]; provinces = ["basin"]
depth = [7.0, 60.0]; spacing = 160; chance = 0.8
width = [3.5, 6.0]; height = [2.6, 4.0]; length = [250.0, 1200.0]
skylight = 60.0; branch = 0.8
hall = [10.0, 30.0]; hall_height = [6.0, 15.0]
sinkhole = [9.0, 18.0]; shaft = [3.0, 5.0]
```
- **Start:** a candidate in the basin seeks the band of the slope where a passage can run, at most 160 m.
- **Passage** (`caves::passage`): a ball a metre, an arch over a flat floor (the lower quarter of the height cut
  flat), `width` and `height` drawn per system. The floor is 0.3 m over the highest water table across it
  (`caves::water_table`) and follows it at most 0.08 m a metre; it runs along the table's contour (not down its
  slope), leaning 0.35 rad toward the fall, winding, steering by what lies 8 m ahead. It ends where a ball would open
  a non-limestone cell, a column outside the basin, wet ground, under the table of its own column, or into the soil
  band; where its floor leaves the depth window; near the sea or a seam (`Probe::off`); or within
  3 m of another passage's wall (`crowds`; a branch is let near its parent for its first 25 m).
- **Branches:** 0.8 per 100 m after the first 25 m, two levels deep, up the slope on their side, half the length, a
  little narrower.
- **Halls:** where a branch leaves (if it fits) and along a passage every 80 m at least where the rock allows: a
  flat-floored room `hall` wide and `hall_height` tall at the passage's floor, made 2 m narrower and 1 m lower a try
  down to the least, else none; it keeps 3 m from other passages, and its floor's layer lies at most `caves::STEP` = 1
  layer over or under every floor of the passage through it (so a player who climbs one block walks in and out).
- **Sinkholes:** along each passage, the first within a third of `skylight`, then at least `skylight` apart, wherever
  the limestone reaches up to the soil band and both parts fit: a bowl (a squashed ball `sinkhole` wide at the ground,
  as deep as a quarter of its width or more where the ground slopes) and a shaft `shaft` wide down to the passage. They
  keep 3 m from other passages and are in the crowding set at their real radius. Only these cut the soil. A system
  with no sinkhole is not made.
- Seed 1, 4 km planet: 94 systems, passages 10,290 m (median system 80 m), 232,366 open cells, 69 halls, 140
  sinkholes, nearest sinkhole 800 m; the largest system 872 m, floor 8.0 to 12.9 m under the ground. Passages lie only
  where the ground is some 20 to 35 m over the sea, 8 to 13 m of cover; halls are mostly the least size. Limestone lies
  under the soil band on 40 % of the land. [0161]
- For the water run: every passage's floor lies 0.3 m over the water table of its columns (80 % or more of stations
  within 1.5 m of it); the main passage is the first in `System::axis` up to its first jump of 1.5 m or more; a spring
  is where the main passage's lowest end is nearest a valley wall; what lies below the table is solid limestone now.
  [0161]
- Not done: running water in it, rubble, marble karst, sinkholes without a passage, larger halls where rock is
  thin. [0161]
- Next kinds in order proposed: sea caves (cliffs on the sea, cut at sea level), magma (chambers under arcs and
  rifts: needs lava as a liquid), deep caverns (the mantle's: geodes, gas, aquifers). [0159]

## Hillside mouths [0223, 2026-11-26]
The developer (2026-11-26): "there are no caves that have a mouth on the surface so they are difficult to find";
chose hillside mouths (and sea caves in the new cliffs, next). World generation 18 (`world::CAVE_MOUTHS`):
`caves::mouths` on each round lava tube (generation 2's walk, Luna's too) and each karst passage, after its
skylights or sinkholes. From stations 10 m apart and its two ends, the ground is read metre by metre up to 40 m to
either side (and ahead of an end); the nearest place where it lies under the floor plus half the passage's height,
at most 3 m under the floor (`MOUTH_DROP`: one climbs a block in), on a steep face (4 m back toward the passage the
ground stands a block over its roof: an arch in the slope, not a trench down a gentle one) is a mouth. A level side
passage of the passage's own balls runs out to a metre past it; it may cut the soil band in every column (`fits_with`
`lip`: a mouth has ground over its lip), and keeps the host rule, the water rule (none toward water), seams and the
spawn. At most 2 a passage, 60 m apart. A mouth's point is in `System::mouths`, apart from the skylights' and
sinkholes' `openings`; a system with a mouth and no other opening is made (a karst with no sinkhole too); `report=1` counts them by kind with a stand line 12 m
out from the nearest. 4 km planet, seed 1337: 76 mouths on 185 tubes, 12 on 39 karst systems; the nearest 313 m
from the spawn (the nearest opening of any kind was 760 m); the cave walk 0.26 -> 0.37 s a load.
Alternatives rejected: wider or closer skylights (still holes from above); a mouth wherever the ground falls under
the roof (on gentle slopes they were open trenches, about 2.6 times as many).
Open: the counts are taste (a mouth needs a steep face: tubes along gentle flanks get few); fissures keep their
open stretches; sea caves in the cliffs are the next step.

## Sea caves [0225, 2026-11-26]
The developer (2026-11-26) chose sea caves in the cliff faces with the hillside mouths. World generation 19
(`world::SEA_CAVES`): the "sea cave" row of `data/caves.toml`, a new shape `sea` (`caves::sea_cave`), in the hard
provinces that stand in cliffs (every land province but the basin) and their rocks. A start (every 32 columns, every
one tried) under 40 m over the sea walks down the slope a metre a step, up to 48 m, to the sea (water over ground under
the sea level; a river or a lake ends it); there, if 2 to 10 m back up the slope the ground stands a block over the
cave's roof (a cliff, not a beach), a level passage runs from the water's edge into the cliff. Its floor is at the
highest tide of the time (1 m over the sea, `caves::FLOOR_OVER_SEA`; there are no tides since 2026-12-21: the waves cut at the waterline, the springs' high water reaches
its floor); it is 4 to 9 m wide and 3 to 7 m tall at its mouth, a flat floor under an arch (an ellipsoid's upper 0.6),
narrowing and lowering to half at its end, 12 to 45 m in, its heading wandering 0.4 rad. Its mouth is where it first
cuts into the ground: from there 5 m in may cut the soil band (the arch's lip, as a hillside mouth's); past that it ends
where less than 4.5 m of ground stands over its roof, and as every kind at its host, water inland, a seam
and `WALL` from another sea cave. It may lie beside the sea where the water's surface is under every cell it cuts
(`Probe::drains`: the sea at its mean stays where it is); every other kind keeps the old water rule. Its mouth is in
`System::mouths` (one each), so `report=1` counts and finds them (the stand line looks back at the mouth from the
sea). 4 km planet, seed 1337: 836 sea caves, median 24 m, longest 43 m, the nearest 367 m from the spawn; the cave
walk 0.37 -> 0.75 s a load. Generation 18 worlds keep their caves to the bit (same report and `made_hash`).
Alternatives rejected: a dry beach at the cliff's foot as the start (the natural cliffs' scree runs into the sea:
1 cave on the 1536 test planet, 61 from the water's edge); a floor at the mean sea (the tide would flood it twice a day
and the sea would drain into it).
Open: taste: how many (836 on this seed) and their size; no waves wash in (the sea has no
swell yet); fissures still have no mouths.

## Hillside caves [0237, 2026-11-26]
The developer (2026-11-26, playing a generation 19 world): "I could not find caves on the surface, maybe we need some
more surface mouths." Measured on that world (seed 303036600, 4 km planet): 96 mouths away from the sea (79 on tubes, 17
on karst) on 107 km2 of land, 0.9 a km2, the nearest 1,336 m from the spawn; every mouth but the sea caves' hangs on a
tube or a karst passage, which lie only in rift and arc basalt and the basin's deep limestone. World generation 20
(`world::HILL_CAVES`): a new shape `hill` (`caves::hill_cave`) and three rows of `data/caves.toml`, by rock:
- **karst cave**: limestone and marble, basin and folded belt (water dissolves it along its joints); 3-6 m wide, 2.5-4.5
  m tall, 15-60 m in.
- **lava cave**: basalt, rift and volcanic arc (a flow front's drained tube); 4-7 m wide, 3-4.7 m tall, 15-80 m in.
- **rock shelter**: sandstone, granite, gneiss, quartzite, schist, andesite, gabbro in every land province (frost and
  water along the joints hollow the foot of a face); 4-9 m wide, 2.5-4 m tall, 8-20 m in, chance 0.6. Shale, slate and
  tuff crumble and are left out.
A start every 32 columns walks down the slope a metre a step, up to 48 m, to the foot of a steep face: 2 to 10 m up the
slope the ground stands a block over the cave's roof, and 2 m on down it lies less than `MOUTH_DROP` (3 m) under the foot
(one walks or climbs a block up to it, not up a cliff). On a slope steeper than some 30 degrees the start itself passes, so most mouths sit part way up a hillside, not at a cliff's foot. From there a level passage runs into the face, its floor half a
metre under the foot's ground: the sea cave's passage (`into_cliff`, shared, to the bit): an arch over a flat floor,
narrowing to half inward, its first 5 m may cut the soil band (the lip), past that it ends where less than 4.5 m of ground
stands over its roof, at its host, water, a seam or `WALL` from another cave of its kind on its face (a lava cave may meet a lava tube, a karst cave a karst passage: their air joins). None on the shore (under
`DRY` + its height over the sea: the sea caves' place). Its mouth is in `System::mouths`. Nothing is placed for the spawn.
`report=1` prints `inland_mouths` (`caves::mouth_stats`: mouths but the sea caves', land km2, a km2, the median gap from a
mouth to the next, the median walk from a land point to the nearest) and the nearest mouth's own point and a stand line
pitched at it.

| seed 303036600, 4 km planet | generation 19 | generation 20 |
|---|---|---|
| inland mouths | 96 (0.9 a km2) | 1,764 (16.5 a km2) |
| median walk from land to one | 905 m | 181 m |
| median gap to the next mouth | 141 m | 52 m |
| nearest to the spawn | 1,336 m | 262 m (a rock shelter) |
| karst caves / lava caves / rock shelters | - | 47 / 36 / 1,585 (median 19 / 21 / 11 m) |
| the cave walk a load | 1.61 s | 2.66 s |

Seed 1337: 2,449 inland mouths, 24.5 a km2, median walk 148 m. The 1536 test planet: 6 -> 204 (0.9 -> 32 a km2, walk 674
-> 109 m). Generation 19 worlds keep their caves to the bit (same `made_hash` and cave report).
Alternatives rejected: more mouths a tube or karst passage (they lie in two provinces' rock only: the shield and the
folded belt would still have none); a mouth wherever any slope falls under a passage (0223's rejected trenches).
Open (taste): rock shelters are many and short (a dark overhang up a slope, often behind trees in a forest); karst caves
are few because the basin's limestone lies under 40 m of sandstone and shale; a karst cave does not join a karst system;
no dripstone or rubble.

## Joint caves [0460, 2026-12-12]
"Still cannot find caves" (the developer, seed 362277500, the 8 km planet). Counted there: 1,694 of the 1,914 inland mouths
were rock shelters some 12 m deep; the long caves were tubes in a fiftieth of the land, karst in its limestone, and
fissures only on the border between two provinces, so a kilometre round a spawn could hold one skylight and no more.
- **joint cave** (`shape = "joint"`, `caves::joint_cave`, generation 32 on): every hard rock of every land province
  (cracks along the rock's joints, widened by water, the roof fallen in up to the surface). Its mouth is a ramp in open
  ground, up the slope where there is one, half a metre down a metre, its hole twice the passage at the top; no steep face is needed. Below `depth[0]` of
  cover it is a passage that winds and falls toward a depth of its own (to 70 m), 3.5-6.5 m wide, 80-260 m long, with a
  chamber some 40 m apart (to 2.2 times as wide) and up to two side passages of half the length left.
- **Dry** (the review: the first draft lay under the ground water, 5 to 11 m down in the middle province, and was full of
  it): the floor stays a metre over `Body::table_at`, so a cave starts where the table lies deep, on hills and in dry
  land; a candidate tries 12 places round it for such a start. None in wet low ground. One whose main passage comes out
  under 60 m is not made.
- On that planet: 1,509 of them (3.75 a km2 of land), 135 m median, 458 m longest; the median walk to a mouth of any
  kind 436 -> 192 m, the nearest one 304 m from the spawn.
- A joint cave that comes within 3 m of another kind's cave is not made (`caves::apart`): it would end in a fissure's drop.
- Held by a test: at least 3 a km2 of land, each walked in and out again, a block a step, all along it, no cell of it under the table.
- It came into generation 32 itself, the day that generation began: a world of generation 32 gets them on its next
  load (caves are made from the seed, not saved), under and beside what was built there before.
- Not done: coarse chunks show no mouth (as every cave), no life or loot of their own.

## Luna's ore and caves
- Luna's ores: `rock-minerals-and-ore.md` (Luna's rock and ore). Her caves: `make`'s, by her rock; the baked chains of
  ADR 0070 are only a map's marks (`report=1`). [0166, 0535]
- One row at the end of `data/caves.toml`, `lunar lava tube`: the round tube rule in mare basalt in the maria,
  `generations` 4 on, 6 to 10 m wide, 4.5 to 20 m deep, 300 to 1500 m, a start every 192 columns at 0.7, a skylight
  every 150 m (with the fallen roof's heap under it), `slope` 0.001 at least (the maria are flat flows). On the
  standard Luna (seed 1): 15 tubes with branches, 210 m median, 1,321 m longest, 6.7 km in all, 44 openings. They stop
  at the anorthosite and in a deep crater. Shape: one round passage, its lower third filled flat, its width waving
  slowly, a heap under each skylight, made by her rock field (the baked chains of ADR 0070 were beaded balls on a random
  walk: 7 tubes, 216 m median, 289 m longest, 12 pits). [0166]
- The kinds of `caves.toml` run on another body without a mantle; a karst needs a sea and is not made on Luna;
  Luna's `caves::water_table` is minus infinity (dry to the bottom). [0166]
- Cost: Luna's world build 0.04 s at generation 3 against 0.72-0.85 s at 4 (the tube walk). [0166]

## What grows in caves, and their lakes (ADR 0643, 2026-12-23)
The developer's yes to "prettier caves: crystals, stalactites, glowing fungus and small underground lakes". The rest is
Claude's choice, for the developer to judge in the game.
- **Growth is clutter** (`grotto.rs`, rows of `data/clutter.toml` with a `cave` table: `at` floor, roof or wall, `way`,
  `share`, `deep`, `bodies`): a pure function of the seed, drawn in the chunk's mesh, taken by a click, only what was taken
  is saved. So **every world shows it, old ones too**, and the server steps nothing.
- By the rock it stands on: stalactites and stalagmites in limestone and marble, under the same drip (bands of columns
  where water comes through); lava drips from basalt roofs; quartz and amethyst, calcite, and olivine on Luna, Mars and
  Mercury, one pocket a 32 m footprint at most; glowing fungus on Terra's cave floors and low walls, one patch a
  footprint at most. Nothing in a hollow open to the sky, in a volcano's, under water, or alive off Terra.
- **One lamp a patch**, its great fungus: a surface traces its three strongest lamps, and where more reach it their light ends
  in a line. The small ones only glow themselves. Taking the great one puts the patch's light out.
- Crystals and fungus are picked up as blocks to put in a wall or on a shelf (ids 4050 to 4054); no recipe takes them yet.
  Dripstone gives a loose stone. Fungus grows back in a year; stone does not.
- **Lakes** (`world/pools.rs`), from generation `CAVE_LAKES` on, so **new worlds only**: a pit of 1 to 4 m dug in the level floor
  of a karst, karst, joint or sea cave (`lake` of `data/caves.toml`), its water 1/8 m under the floor round it. Every side is
  rock at the water's height, so it lies at rest as generated: nothing is stored and nothing stepped until somebody digs
  into it, then it runs as any water. Not fed by the ground water, so one bailed out stays empty. This is the exception to
  "caves made dry" (0461). The caves themselves are as the generation before left them, to the bit.
  The wind's waves are kept off their surface (`water::CAVE`), but not yet off one woken by a dig near a coast.
- Not done: a lake across a face's seam, drips that fall and sound, life in the lakes, underground rivers.

## The other worlds' caves (ADR 0667, 2026-12-24)
The developer: "make all moons and planets also get their relevant atmospheres, tectonics ... and caves, lava tubes etc..", and "half the
fun of this game will be exploring new worlds and enjoying the alien looks". Which world gets what is Claude's choice, for the developer
to judge in the game.
- **30 worlds, 24 kinds** at the end of `data/caves.toml`, generation `LANDMARKS` (40) on, so **new worlds only**. Great tubes with
  fallen-in roofs on Luna, Mars, Venus, Mercury and Io (Titan's in frozen water lava); pits on Luna; gypsum and ice caves on Mars; sulfur caves
  on Io; tall cracks in the ice of Europa, Ganymede, Enceladus, Tethys, Dione, Rhea, Miranda, Ariel, Titania, Triton, Pluto and Charon; halls in a
  row on Callisto, Mimas, Iapetus, Umbriel, Oberon and Triton; a row of white halls on Ceres; mazes on Titan; Hyperion a sponge of holes; rubble holes in the smallest. The
  gas planets have none. Terra's caves stay as they are.
- **By weaker pull, wider:** a tube is 10 to 40 m wide where Terra's is 4 to 9, as the real ones are thought to be. Not to scale: Luna's
  may be hundreds of metres.
- **A floor and a roof a column** (`caves/hollows.rs`), not balls along a line: a fallen roof is a heap that one walks down. What does not fit its rock,
  lies by a lake, a vent or the sea, or does not hang together with a door is left out, and two of one kind meet on a level or keep 3 layers between; a roof is at least 3 layers. A test walks in at the first door of
  every system to at least a third of its floor, and asks a step of at most a block and two of headroom. Each column becomes one narrow ball, so digging, meshing and saves
  see any cave. The price is memory: up to 1.3 million balls, 71 MB, on a full-size Venus (`docs/perf-debt.md`).
- A kind may name its worlds (`bodies = ["Hyperion"]`) where rock provinces do not tell them apart. A kind is a byte: 255 at most.
- **Growth** as Terra's (`cave` rows of `data/clutter.toml`), by rock: glowing ice, frost and icicles in ice; sulfur and glowing crusts on
  Io; spinel on Luna; gypsum on Mars; soda on Ceres; tholin and tar drops on Titan; galena on Venus. Nothing alive, no recipe takes them. Ids 4055 to 4062.
  They also show in older worlds, where such rock already had a cave.
- Not done: no sounds of their own, no liquid methane in Titan's caves, coarse chunks show no mouths (as every cave).

## One sea under all of Europa's ice (ADR 0707, 2026-12-26)
The developer looked for "underground oceans on europa" and found "a couple super small ones": the halls of 0647 lay under 5 % of the moon, half of that
hollow. From `world::SHELL_SEA` (generation 44) one sea lies under all of it.
- **Not caves**: its hollow is a function of the direction (`world/shell_sea.rs`), made a footprint at a time and kept; as cave spans its 48 million
  columns (at a 12 km Terra) would fill some 400 MB. `Body::col_caves` gives it merged with the caves it meets, so meshing, digging, water, growth and
  ore read it as they read a cave. Past a face's edge it gives the next face's column: no wall along a seam.
- **Shape**: the ice is some 18 m thick (5 to 45), with keels under it. Under broken ground the floor is 18 to 28 m deep, for a space suit or a steel hull;
  everywhere else some 45 to 78 m, with mounts up to 30, for titanium; chasms (`ice sea chasm`, one in some 400 m) go to 170 m, open to the sea. So the broken ground is
  still the place to go down first, and the sea is under the feet everywhere.
- **It does not run dry**: stored water beside untouched sea is held at the sea's level (`Liquids::hold_shell`), at most 1/8 block a step, booked as
  poured. A shaft fills to the level in about a second.
- **It does not freeze solid**: the rule for water under no air froze or boiled a whole column of sea at once under any hole. Now water under the ice is at rest,
  and a hole open to space gets one block of ice at its top after 25 s (`phases::SKIN_S`, taste default).
- The europium lumps lie in its floor wherever that is (`ore::place`). `/goto europa` lands on broken ice, `/goto europa sea` (creative) in the water.
- Only water that touches the sea is held so; oil in it, or anything spilled over the ice, runs on as anywhere.
- A diving craft melts a hole as wide as it is, the lid that froze over its shaft too: near a cube's corner, where a column is 0.65 m, three were too narrow.
Alternatives rejected: more and larger halls (still walls all round, and memory for each ball). Older worlds keep their halls.
Open: coarse chunks show no sea (as every cave), so a spectator sees it only near; what the drawing costs on the PC (`docs/perf-debt.md`).

## Cost
- A planet load's cave walk on the 4 km planet: 0.14 s (generation 1 before review) -> 0.30 -> 0.73 (generation 2)
  -> 2.26 s (generation 3), on the server and every client; chunk jobs 403 -> 478 us from the flow noise
  (`docs/perf-debt.md` rows). [0159, 0160, 0161]

### Each ice moon's caves in a hue of their own (ADR 0694, 2026-12-25)
All 22 ice worlds' caves glowed the same blue. A row's `glow` in `data/bodies.toml` is the hue its glowing ice and its light take
(`bodies::tinted`, and `world_hue` in shader_models.wgsl, line for line): as bright and as far from white as painted. Drawing only, so it shows in
every world there is. A test holds the hues apart. The block a player takes home and sets down is blue as before.

### No roof hangs in the air (ADR 0695, 2026-12-25)
Where a tube's roof had fallen in all round a piece of it, the piece hung in the air (415 of 5,253 caves of one system). From generation 42
(`world::KIND_START`) `hollows::fallen` opens such a piece to the sky: roof joined side by side to neither standing rock nor a roof that is. A
column that may not be opened stands whole. In the same generation a formation (ice spire, boulder, arch) puts its foot at the lowest ground
under it, and none stands where that is more than 3 blocks lower than its middle, or where the foot would come through a cave's roof. The ground of older worlds is as it was.

## No longer holds
- The spawn keep-out (64 columns for the kinds, 100 and 40 for the old worms, a walk's end near the spawn) [0159, 0160]:
  dropped 2026-12-18 (rock-minerals-and-ore.md, [draft] Nothing keeps off the spawn); `caves::CACHE_VERSION` 6.
- 0159's generation-1 tube as the lava tube of new worlds: kept for generation 1 only, replaced by the round tube at
  generation 2 (0160).
- 0159's "the kinds ride on the mantle flag" shortcut: replaced by the generation number (0160).
- 0159's volcanic arc without basalt (no tube starts there): replaced by 0160's flows.
- 0159's target of 8 tubes on seed 1: replaced by 0160's 98.
- 0063's limestone worm on generation 3 mantle worlds: replaced by karst (0161).
- 0159's/0160's `Body::candidate_of` plant crown check as written: made cheaper in 0161 (same answer).
- 0166's table of baked chains versus round tubes for Luna: decision made (B); the baked tubes of ADR 0070 stay for
  generations up to 3 only.
