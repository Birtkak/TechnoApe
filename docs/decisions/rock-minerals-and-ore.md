# Rock, minerals and ore

Rock by province, the ore bodies and their ledger, the changed rock around ore, ore samples and prospecting,
pressure and the rocks and minerals that form by it, and the generation numbers. What holds today. Numbers in
brackets are the ADRs (`archive/NNNN-*.md`) a decision came from; INDEX.md lists every number. Caves: `caves.md`.

## The developer's calls
- The ground goes 192 m deep (the crust), hot and undiggable below for now (later: the mantle, below). Real rock and
  mineral names on the "looking at" label; no map; ore is found by eye from gravels, stains and plants. One palette
  draft per rock, shown on a look sheet before any is accepted. `ore-budget.md`'s numbers are kept per block. [0063]
- Every rock and mineral must be something to find, mine and craft with; real-world logic decides where it is. [0063,
  0158, 0166]
- Nothing in generation is placed for where the spawn is, except copper (2026-11-18): from generation 2 only the
  copper kinds keep a ring round the spawn. [0160] And nothing is kept off it either (2026-12-18): "Every ore and cave
  and biome and whatever is purely completely random. Only thing for now that u need to check is that loosely there is
  relevant closely some copper"; ores must still be findable, so no one is stuck in a playtest. ([draft] Nothing keeps
  off the spawn, below.)
- Ore must be something to look for: loose samples on the ground above every body and a prospecting strike that says
  what is near and how strong (2026-11-16). [0138]
- A body dug almost empty must stop ringing rich from inside its own void (the developer's report, 2026-11-16). [0138]
- Pressure is part of the world's model (2026-11-18); rocks and ores form at depths set by pressure and heat. The
  content (rocks, colours, hardness, diamond) is a draft for the developer; the lower mantle (bridgmanite) is `later`
  (no pick can dig it yet): a taste call. [0158]
- Open calls the halo ADR left for the developer: new block rows over a look on the host (the host is not seen in a
  halo); two grades a mineral and the reaches (tuned by playing); coal without a halo; whether the halo should also
  show where the 4 m soil band is thin (cliffs, river cuts); the quartz-veined rock's painting should carry its veins
  (the placeholder reads as mottled rock). [0095]
- The rocks' and ores' looks are drafts, back to the developer. [0063]

## Rock
- **The deep crust.** `world::deep_layers(n)` adds whole layers under the old 64 m crust until it is at least 192 m
  (none under 768 m of radius, so the small planets keep theirs). The surface keeps its radius; every layer index
  moves up by that many. Below layer 0 nothing is diggable (`Shape::fits`). [0063] (The mantle later put diggable
  ground below this floor on bigger worlds: `deep-world.md`, ADR 0154.)
- **Provinces** (`bake::rock`, stage 9): shield, basin, folded belt, volcanic arc, rift, ocean floor, from the plates
  (distance to collisions, arcs, rifts; old sutures are folded belts too). The map carries a `rock` byte per cell;
  a map without one has no rock, no caves, no ore. [0063] (Luna's provinces: Luna section below.)
- **The rock rule** (`data/rocks.toml`, `rock::ROCKS.at`): each province's layers top down from a datum 60 m over
  the sea, folded by noise of the province's amplitude and wavelength. The mesher's fill (`generate`, from the tile's
  `rock` per column) and `generated_under` ask the same rule under the 4 m soil band. `Body::rock` is the one rule
  the mesher, `generated_under`, physics and the ledger ask (ADR 0062's one generated block). [0063, 0158]
- **Basalt flows** (generation 2): a province row may state `flow = { rock, share, thick, width }`
  (`rock::Flow`). The volcanic arc does: `basalt`, share 0.5, 30 m thick, fields some 700 m across, lying from the
  ground down (not from a datum). `Body::rock_at` puts the flow's foot radius in `Rock::flow` where a slow noise of
  the seed is over a cut that leaves `share` of 4096 directions over the sphere (worked out once a map load);
  `Rocks::at` returns the flow's rock over it. Every reader already asks `Rocks::at`. The fields are isotropic
  (stretching them downslope was left out). No mineral is hosted in tuff, andesite or basalt, so the arcs' ore is
  where it was; gravel and rubble go by the block dug, so a flow gives basalt's. [0160]
- **Heat** (`Body::heat`): the bake's year mean at the ground plus the province's `heat` a metre down (13.6 C at the
  spawn's ground, 42.8 C at the crust's floor, seed 1337). [0063]
- **The mantle's rocks (pressure and heat).** `data/rocks.toml`: `density` (the crust's, 2700) and a `[mantle]` table
  with `density` (3300), `wobble` (metres) and `[[mantle.rock]]` rows top down, each `block`, `pressure` (MPa),
  `heat` (C), `slope` (MPa a degree). A row takes over, going down, where the column's pressure reaches
  `pressure + slope * (T - heat)`. The first row ends the crust. Checks at load: pressures rising row by row,
  0..1000 MPa, slope within +-0.04 MPa a degree (so a column crosses each boundary once), heat -50..2000 C, densities
  1000..20000, wobble 0..20 m. `Body::rock` asks it under R - 192 m + 64 m (`MANTLE_LIFT`) on a body with a mantle.
  The pressure there is the sea-level column's (`rock_weight(R - 4 m, r)`: isostasy), the heat the province's
  gradient under the column's year air (`Rock::air`, filled with `Rock::wobble` by `rock_at` on a mantle body only);
  each boundary moves by the wobble (fold noise at 600 m width, +-4 m). A boundary steps where a province does. [0158]

  | Rock | Block, rubble | Where | Hardness, grade |
  |---|---|---|---|
  | peridotite (upper mantle) | 58, 191 | 10.07 MPa at 42 C, slope -0.04: the crust's floor, thinner under hot rifts | 10, 1 |
  | ringwoodite (transition zone) | 59, 192 | 33.0 MPa at 95 C, slope +0.03 | 12, 2 |
  | bridgmanite (lower mantle) | 60, 193 | 56.7 MPa at 148 C, slope -0.03 | 15, 3 (`later`) |

  Seed 1, 4 km planet, under the spawn: crust floor 192.9 m, ringwoodite 544.9 m, bridgmanite 898.0 m, mantle floor
  1246.2 m. The crust's floor is no longer one radius: anything that assumed exactly 192 m asks `Body::rock`.

## Pressure
- `Body::pressure(face, i, j, z) -> Option<f32>` (beside `Body::heat`, None without a map), MPa: one atmosphere
  (0.101325) at the top, plus fresh water (1000 kg/m3, at the surface g) from the water's top down to the ground
  (`water_at`), plus the rock from the ground down: the crust's density above R - 192 m, the mantle's under it, with
  the gravity inside the body of ADR 0152 integrated in closed form (`world::frames::pull_integral`). In the game's
  doubled gravity (19.62 m/s2): about 0.053 MPa a metre in the crust, 0.065 to 0.073 in the mantle; 10.35 MPa at the
  crust's floor and 81.7 MPa at the mantle's floor under the 4 km planet's spawn. Generated only: digging does not
  change it. The planet's surface g is used on every body (a shortcut until Luna's own deep). [0158]
- Nothing reads the field yet except the mineral windows (air, liquids, collapse, suits are the next steps). [0158]

### The geotherm: a sphere's steady conduction from the province's gradient [0197, 2026-11-24]
(Since 2026-12-23 a molten core's own heat comes on top near the core, and the values at the core's top below are conduction's alone: deep-world.md, "Rock at a molten core is as hot as the core".)
From generation 11 (`world::GEOTHERM`) the rock's heat is the year's mean air at the top plus `Body::geotherm`:
g R d / (R - d) = g R (R - r) / r, the steady conduction of a sphere (T = a + b / r) whose gradient at the top is the
province's `heat` g (its heat flow over the rock's conductivity), R the top's radius (the ground in `Body::heat`, the
sea's level in `Body::rock`). Under the core's top (`iron` x R) it holds that value: the core convects. Every reader goes
through it: the deep minerals' windows, the mantle's rock, generated lava, lava cooling, water boiling, `report=1`.
Volcanoes add their chamber and conduit on top (`volcano_heat`). Before 11 the straight line g d, to the bit.
The developer's call (2026-11-24): today's gradients with the real curve; a gradient from the body's real interior
temperature (Earth's core top about 3700 C) over its depth in blocks was rejected: 2.1 C/m, water boils 40 m down.
4 km planet over the air, shield / arc: 6.1 / 17.7 C at 50 m, 25.2 / 73.5 at 200 m, 157 / 458 at 1000 m, 211 / 615
at the core's top 1243 m down (the line: 149 / 435). Luna's 0.02 C/m: 1.0 at 50 m, 4.8 at 200 m, 92 at her core's top
920 m down (her core a fifth of her radius makes the curve rise five-fold there; the line 18).
Seed 1: diamond's 8 bodies stay 8 (586 to 671 m before, 587 to 656 after); the mantle's tops under a shield / a rift
move by 1 to 25 m (ringwoodite 536 / 603 to 540 / 622 m, bridgmanite 907 / 829 to 896 / 804): no row's window moved.
Alternatives rejected: a new number per body (an interior temperature): not needed for this rule.

## Ore bodies
- Ore is counted objects placed from the map and the seed when the planet loads (`ore.rs`, `data/minerals.toml`),
  the same on the server and every client. Kinds have a shape (lump, vein, seam, layer, blanket, cap, bog, gravel),
  the budget's count and blocks per body (scaled by area on other planets, at least one), depth, provinces, host
  rock, biomes, a ring from the spawn (copper only from generation 2, below), a gravel kind in the stream bed below
  and a gossan blanket over deep ones. A body is an ellipsoid solved from its blocks; grade (ingots per block) is
  3, 2, 1 from its middle out. **One rule** `Body::ore_at` (ground, not a cave, first body wins) is what
  `generated_under`, `generate` at level 0 and the count ask. [0063]
- Ore blocks are their own blocks (malachite, chalcopyrite, ...), not flecks over the host rock; the sign blocks
  (copper, tin and gold gravel, gossan) are loose. A `host` on a ground-following kind is refused. [0063]
- Caves are made before ore; a cave cell is never ore. [0063, 0159]
- **Minerals with a window.** Optional `pressure = [min, max]` (MPa) and `heat = [min, max]` (C): a body is placed
  only where `Body::pressure` and `Body::heat` at its middle's column and layer lie inside both; its host rock is
  checked by `Body::rock` (the mantle's rocks). Such a kind may lie 1400 m deep on a planet with a mantle only, is not
  cut at the crust's old floor (`OreBody::span`), and has no halo, gossan or gravel. Kinds with a window come last in
  the file (and the gossan's kind is placed before them), so the crust's kinds keep their indices. [0158]
- **Diamond** (ore, block 61, rubble 194): 8 lumps of 60 blocks, 560-900 m down, 36-56 MPa and 0-110 C, host
  ringwoodite; no rift or arc; ingots in the report are gems by the ore grade rule. No item, recipe or use beyond its
  rubble. Seed 1, 4 km: 8 bodies, 481 blocks, 595.6-695.0 m down, nearest 985 m from the spawn. [0158]
- **Only copper near the spawn (generation 2).** `near` stays on copper gravel and deep copper; the rings of tin vein,
  bog iron, banded iron, coal seam and lead pocket are gone with generation 1 (0535). [0160] (The spawn keep-outs this kept were dropped
  2026-12-18: [draft] Nothing keeps off the spawn.)
- **Ore per body.** A kind's body (`ore::Kind::body`) is its provinces' (`rock::Province::body`); a row whose
  provinces are two bodies' is refused; a kind is made only on its own body. Rings apply to the
  home's kinds only (another body's row with a ring is refused). Counts are on the kind's body's standard size:
  `count * (n / bodies::columns(body, 6144))^2`. Order: another body's mineral rows come after the home's (after the
  deep kinds); the parser refuses a home row after another body's. Gravel kinds need rivers (none on a body without),
  deep kinds need a mantle. [0166]
- The budget lives in `report.rs` (`BUDGET`) until `data/budget.toml` exists with the recipes. [0063]

## The ledger
- `World::ore_left` is one list: every world body's ore bodies in body order (the home's first, so its indices are
  as before); `World::ore_base(body)` is where a body's part starts. The server opens it with the exact count before
  a save's edits (`open_ledger` counts every body), and `set_block` / `put_edit` move it when a body's own ore leaves
  or comes back to one of its cells (`tally` and `ore_recount` book at `ore_base + k` against that body's own ore
  block; `ore_cell` answers on any body). The soak checks every tick that it equals a recount from the edits
  (`Server::ore_ledger`). Clients keep none. The ledger is never saved or sent: no format or version change. [0063,
  0166]
- A dig of an ore block takes it from its body; ore in rubble is counted as the body's until carried off (ADR 0093,
  outside this doc's list).
- `technoape-server report=1 seed= planet=` prints provinces, caves, heat, every element's and kind's bodies, blocks,
  ingots, budget, nearest distance and depth, and `nearest_at` (the nearest body's direction, for `run=stand at=`);
  each kind with a halo lists `halo_blocks` per grade; each kind with a sample gives `"samples": n`; the `deep` field
  gives the mantle's depths; Luna's part follows Terra's as `"luna": {n, made_hash, provinces, baked_tubes, caves,
  minerals}`; a kind's cave line also gives `longest_m`. `made_hash` and `made_hash_crust` (caves and the crust's
  kinds' bodies) are printed. [0063, 0095, 0138, 0158, 0166]
- Caves and bodies are made with `engine::same`'s maths, the same to the bit on Windows and Linux on one map
  (`bake-and-landforms.md`, "The same world on every system"); `made_hash` compares two machines. [0063, 0095, draft 2026-12-23]

## Alteration halos
- Six block rows (ids 100 to 105): iron-stained rock, copper-stained rock, quartz-veined rock, greisen, bleached
  rock, dolomite. A new row, not a look on the host: an altered rock is a different rock. [0095]
- Per mineral (`halo`, `halo_m` in `data/minerals.toml`, grades outermost first):

  | Kind | Host | Outer grade | Inner grade | Reach |
  |---|---|---|---|---|
  | deep copper (chalcopyrite lump) | arc, belt | iron-stained rock | copper-stained rock | 8 m |
  | tin vein (cassiterite) | granite | quartz-veined rock | greisen | 4 m |
  | banded iron (hematite layer) | shield | bleached rock | iron-stained rock | 6 m |
  | lead pocket (galena) | limestone | dolomite | iron-stained rock | 4 m |
  | gold vein (gold quartz) | belt | bleached rock | quartz-veined rock | 3 m |
  | uranium (pitchblende) | granite | bleached rock | iron-stained rock | 3 m |

  Coal and the bodies under the ground (gravel, cap, bog, blanket, gossan) have none. [0095]
- **The rule** (`OreBody::halo_grade`, `Body::halo_at`): a cell is in a halo when it lies inside the body's ellipsoid
  with each half axis grown by `halo_m` and not inside the body; grade g reaches `halo_m (1 - g / grades)` out, so
  the richest grade is next to the ore. Each cell's reach is frayed by a hash of the cell (`FRAY`, 15 % either way);
  where two grades meet they mix over 30 % of the reach. Where two halos meet the higher grade wins, the first body on
  a tie. A cell goes to the body's frame once (`OreBody::local`). [0095]
- Asked only of rock under the soil band (4 m) that is no ore and no cave: `World::generated_under`, the mesher's
  fill (`generate`, level 0, before the ore), `ore::count_halo`. Halo rock holds no metal and is never `ore_cell`;
  the ledger is untouched. `World::set_ores` registers a body as wide as its halo reaches (`HALO_MAX` 12 m caps
  `halo_m`). `count_halo` and the mesher's padding ask a face's own columns only (bodies keep 6 columns from a seam,
  halos reach up to 9 m). Halo rock has its row's hardness (these 6 to 9; granite 9) and drops itself when dug. [0095]
- The halo lies under the soil band, so it shows in a dug face, a cave or a cut; at the surface a deep copper or
  banded iron body is signed by its gossan. [0095]
- The rule is part of what a client derives from the map: client and server must be one build (no protocol number).
  Placement of bodies did not change (`made_hash` did not move). [0095]

## Ore samples and prospecting
- **Samples.** A `[[kind]]` of `data/minerals.toml` may name `sample = "<item>"`: copper cap and deep copper the
  copper nugget, tin vein a tin pebble, banded iron an iron pebble, coal seam a coal lump, lead pocket a lead pebble,
  gold vein a gold nugget, uranium a pitchblende pebble (stack 16, `data/items.toml`). Each has a pick-up row in
  `data/clutter.toml` (`on = []`) and a model in `data/models/` (`tools/paint_clutter.py`). `clutter::sample` rolls per
  column each body in the column's tile whose spread covers it: the body's footprint from above, each half axis at
  least `SAMPLE_SPREAD_M`, with chance `(1 - q) / SAMPLE_EVERY_M2` (q: 0 at the middle, 1 at the rim, squared), so
  densest over the middle, none at the rim, however deep the body. `pick` asks it before the biome's roll: a sample
  is a pick-up like flint (deterministic from seed and column, never under water, taken once, drawn by the mesher,
  checked by the server). A sample holds no metal: the ledger, `made_hash` and ore counts do not move
  (`shortcut:` nuggets become smeltable with the copper age's recipes). `items::Items::parse` refuses a sample that
  names no item. A pick-up taken at a column before this now hides the sample there. [0138]
- **Prospecting.** A `[[material]]` has `prospect = <metres>` (flint 16, 0 to 64, checked at load). In survival the
  place button with a tool of kind `pick` or `any` whose head reaches, on hard rock (`items::knaps`: rock, ore, the
  altered rocks), is a prospecting strike: at most one a second a player, a use of the tool; it reuses
  `ToServer::Strike` (flint in hand knaps, a prospecting tool prospects). The server answers that player only
  (`ore::prospect`, new `ToClient::Prospect(Vec<(element, band)>)`): per element with ore left in the ground on the
  struck face, the distance d from the cell to its nearest body's ellipsoid surface (exact, `ore::to_surface`; 0
  inside) gives a band against the range R: rich under R/8, strong under R/3, some under 2R/3, traces under R; the
  three strongest, no direction. The client shows "copper: strong, tin: traces" or "the rock rings empty" in the chat,
  chips the face and plays the knock, higher the stronger the best band. The bot's `prospect dx dy dz` prints
  `{"bot":..,"prospect":[["copper","strong"]]}`. [0138]
- **A mined body fades.** The distance is to the body as generated, but its band drops with the share of its ore
  still in the ground (ledger `left` over the opening count `ore_open`): at 1/2 or more unchanged, under 1/2 one band
  down, under 1/8 two, under 1/32 three; a band below traces is no answer. No wire or save change. [0138]

### Prospecting points the way; heads and the hammer reach further [0242, 2026-11-26]
The developer chose "better prospecting" over an ore map: still a skill-based search, but no longer a blind
hot-and-cold walk.
- **A bearing.** `ToClient::Prospect(Vec<(element, band)>, Option<ore::Bearing>)` (a format on the wire): the way
  from the struck cell to the middle of the strongest body heard (the highest band after the fade, the nearest on a
  tie), as coarse as that band: traces none; some the nearest of 4 compass ways; strong and rich the nearest of 8,
  with up or down past 30 degrees of elevation, else level; steeper than 60 degrees (`ore::STEEP_DEG`) only "above" or "below", where a compass way would be noise (`ways` 0). It points at the body's middle, not its nearest part: struck at a long vein's tip it points along the vein. On a tie the bearing goes to the element listed first. North is the body's +z, as on the compass
  (`nav::north_east`); `Bearing { ways, sector, tilt }`, `sector` 0 north counting east. The client ends the chat
  line with "-> NE, down" and shows an amber plus on the compass strip at that bearing for 8 s
  (`play::PROSPECT_WAY_S`). The bot prints `"way":"NE, down"` (null without) and `follow m` walks m metres that way.
- **Range by head.** Unchanged in the data: flint 16, copper 24, bronze 32 (`[[material]] prospect`; no iron
  material yet: iron's head gets 48 when it is added). New: a **hammer** (the copper and bronze hammers that until
  now did nothing, `tool = "hammer"`) is the prospector's tool: it prospects at `items::HAMMER_REACH` (1.5) times
  its head's range within `PROSPECT_MAX` (copper 36, bronze 48). No new item or recipe.
- **Across a seam.** A strike now hears bodies on other faces: within the reach by the straight distance to the
  body's middle, then the strike's point laid into the body's face grid by the grid's tangents at its middle
  (`OreBody::distance_from`) and measured to the ellipsoid as before. Close within a few tens of columns, which is
  all a 64 m range needs. Replaces 0138's "only the struck face's bodies".
- The fade holds: the bearing points at the strongest body after the fade, so a mined body's bearing coarsens
  with its band.
- **Samples easier to spot** (the developer: "more defined so it's easier to spot"). `tools/paint_clutter.py` draws
  every sample half as large again (`SAMPLE_GROW` 1.5, about the cell's middle) with a colour per metal: bright
  native copper (its own ramp; the copper tools keep theirs) with a sparse teal malachite crust (green would hide
  in grass), rust-red banded iron, dark tin crystal, blue-grey galena cubes, gold, black coal,
  pitchblende under more yellow crust; lone near-white glint pixels on the metal and crystal faces (copper, tin,
  lead, gold). shortcut: the glint is painted, not a sparkle that follows the sun; a shader sparkle waits for the
  renderer's session.

  | Number | Value | Where |
  |---|---|---|
  | Samples a square metre at a body's middle | 1 / 40 | `ore::SAMPLE_EVERY_M2` |
  | Least half width of a body's sample spread | 6 m | `ore::SAMPLE_SPREAD_M` |
  | A flint head's prospecting range | 16 m | `data/items.toml` `[[material]] prospect` |
  | A hammer's range over a pick of its metal | 1.5 x | `items::HAMMER_REACH` |
  | Elevation past which a bearing says up or down | 30 degrees | `ore::bearing` |
  | Seconds the way shows on the compass | 8 | `play::PROSPECT_WAY_S` |
  | Longest range a material may have | 64 m | `items::PROSPECT_MAX` |
  | Seconds between answered strikes | 1 | `items::PROSPECT_WAIT_S` |
  | Band edges | R/8, R/3, 2R/3, R | `ore::band` |
  | Share left under which a body drops one, two, three bands | 1/2, 1/8, 1/32 | `ore::FADE` |
  | Elements an answer names | 3 | `ore::PROSPECT_NAMES` |
  | The knock's pitch | 0.85 empty, 1 + 0.12 (band + 1) | `crates/client/src/frame.rs` |

### A strike hears a faint ring from further off; the gravimeter says what to do [0528, 2026-12-18]
The developer's playtest (2026-12-18): early prospecting gave no heading to go and find iron by, and the gravimeter was
not clear to use. A prospecting strike now also answers what lies past its range and within `ore::FAR` (50) times it
(`ore::prospect_far`: flint 800 m, copper 1200 m): per element not heard near, with ore left, the way to the middle of its
nearest body, one of 8 compass ways and no depth, the nearest three. The client adds "A faint ring from further off: iron to the
north-east" to the line and, with nothing near, shows the nearest's way on the compass. On the wire `ToClient::Prospect`
carries the list as a third field (client and server of one build, as `Welcome`'s hashes require). Not measured on a baked
planet whether iron always lies within a flint's 800 m: if not, raise `FAR`, not the bodies.
The gravimeter's line drops the absolute pulls for plain words: the difference in mm/s2, what it means (heavier: dense ore
near; lighter: caves or loose ground; plain rock) and the next step (set it down some 20 steps towards the heavy ground and
read again; heavy with no pull to a side: dig here). The reading itself (0511) is unchanged.

ADR 0595, 2026-12-23: the developer's playtest ended without iron. Eight strikes over 1.5 km named lead and aluminium, never
iron: it was the seventh ore by nearness, 875 m off. So the ring names the nearest three and always iron and tin
(`ore::SOUGHT`); `ore::FAR` is 80 (flint 1,280 m, copper 1,920 m), as the open point here asked: in seven worlds on the
standard planet (12,288 columns) the nearest iron lay 156 to 1,007 m from the start. A shallow body under water counts only
where that ore has no dry one in reach. No body is moved, no format changed. The journal has a page "Finding iron".

### Luna's iron craters hold nickel a pick can take (ADR 0696, 2026-12-25)
From generation 42 (`world::IRON_CRATERS`) the 3 m lens under a `metal crater`'s dust is meteoric iron and the lumps under it (ore `nickel`)
are taenite: an iron pick takes both, and the blast furnace has nickel from taenite as from a meteorite's. They were the core's iron-nickel,
which waits for a grade 4 tool nobody has, so Mars's sabatier reactor (two nickel ingots, on the main path to fusion) hung on a lump that one
meteorite in three leaves, four falls in a year of some 236 hours. On the standard Luna a lump lies 100 to 1,600 m from the ilmenite and
merrillite a player digs there anyway. `costs::every_step_to_the_fusion_engine_can_be_made_with_what_came_before` holds the whole path.
Older worlds keep theirs (`Body::struck_iron`). Rejected: a pick for iron-nickel itself, which would open Terra's core too.
Replaces: 0166's block of the meteoritic iron.

### Choose the ore you prospect for; a strike answers in metres (ADR 0600, 2026-12-23)
The developer's calls: "let's make it so u can select what u are prospecting for", deep veins must not take an hour of searching, and the
answer's form "Iron 200m EAST, 21m DOWN". A prospecting tool is set to any ore or to one (`data/prospecting.toml`: name, colour, the
least range a tool needs to be offered it), with Shift and the wheel; the client keeps the choice (`prospect_for`) and sends it with the
strike (`ToServer::Seek(block, element)`; `Strike` is any ore), so the server keeps no state for it.
- `ore::prospect` measures from the player's feet: metres along the ground and one of 8 ways to ore of the body that still stands (within 24 columns the nearest,
  further off the first on the way to its middle, so a mine dug into it is not pointed at), and metres down to its top (UP: to its underside). With ore in the player's own column there is no way, only the depth, and it is the
  number of blocks to dig. Reach is `ore::FAR` (80) times the tool's range, near and far alike.
- Any: the nearest body of each ore, the three nearest ores and always iron and tin. One ore: its nearest body at the ground and its nearest
  deep one, so a patch never hides the vein. A body with under 1/32 of its ore left is silent (`ore::SPENT`);
  until then it is told as any other.
- The nearest's exact way shows on the compass for 30 s in the ore's colour; each chat line is in its ore's colour.
- Test on a baked planet: iron at 58 m, coal at 12 m and gold at 78 m are each stood over after 2 strikes by the compass mark, 2 to 5 by the
  words alone.
- Formats: PROTOCOL 0x7A_0033 (`ToServer::Seek` last; `ToClient::Prospect` is now `ore`, `reach`, `finds`). No save change.
Replaces: 0138's bands (traces to rich, and their fading as a body is mined), 0242's coarse ways and 0528's faint ring in a strike's answer.
`ore::Bearing` stays for the gravimeter.
Open: which ores each tool is offered, and how far it hears, are first guesses for the developer to judge.

### A hammer prospects, and the flint pick before there is one (ADR 0701, 2026-12-25)
The developer, 2026-12-25: "prospecting text on the pick instead of the hammer?" A strike and its line over the hotbar are the hammer's
alone, at 1.5 times its head's range as before (0242); a copper or better pick only digs. The flint pick keeps its 16 m (heard at 1,280 m):
the first hammer is copper, and the first malachite lay 500 to 1,400 m from the start in four worlds.
Replaces: 0138's and 0242's prospecting pick.

### The flint pick finds copper gravel and bog iron alone (ADR 0748, 2026-12-26)
The developer, 2026-12-26: "lets make the flint pick only find bog sources", "or copper gravel". A head's material lists the kinds of body its
tools find (`seeks` in data/items.toml; none listed: every kind). Hafted flint: `copper gravel`, `bog iron`; its reach stays 1,280 m. Malachite,
tin, coal and the deep layers are told by the copper hammer on, whose head takes 27 copper gravel. On a world with neither, the flint pick
finds nothing and says so. Replaces: 0701's flint pick that finds copper, tin, iron and coal.

### The gravimeter: prospecting by mass [0511, 2026-12-17]
The `gravimeter` (block 1006; the draft `gravimeter` model of tools/paint_gravity.py: a riveted steel case on three levelling feet, a
dial and lamp in its hatch, the spring's glass tube on top; steel plates, glass, copper wire and a steel ingot): placed, the place button
reads the pull where it stands (`engine::gravimeter::read`): the planet's smooth pull there (`World::gravity`, the interior as a sphere)
and the anomaly within 64 m of what the land's shape does not explain: each cave cell (less plain rock's 2,600 kg/m3), each ore cell
(its density less rock's) under the column's ground layer, and every edit (what is there less what formed there), each pulling as a
point mass by the world's own constant (`Interior::k`). The soil, the plants and the hills are the model and are taken out, as a
surveyor's terrain correction takes them: summed as they stand, the land's own relief swamped an ore body on the 8 km planet (its
+1.0 mm/s2 over it against some 0.6 of land, and nothing past the reach). Columns over a face's seam are counted (each mapped
through its direction to the face it lies on). The line: the pull to 0.1 mm/s2,
the mean, the difference to 0.01 mm/s2 and which way the ground pulls most across it. So it is a surveyor's anomaly with the land's
shape taken out: dense ore reads more, soil, caves and bauxite less, a hill mined away less, a building more. The ores have their real
densities (a block row's `density`, kg/m3, Handbook of Mineralogy: hematite 5,260, galena 7,500, cassiterite 6,950, chalcopyrite 4,200,
coal 1,350, ...); `recipes::density_of` takes it, so an ore block weighs its own. Sizes: a 12 x 12 x 4 m body of hematite 20 m under it
reads +6.1 mm/s2 on the 531 m test planet (6.9 by its excess mass as one point); the world's constant goes as one over the radius, so the
same body reads about 0.8 mm/s2 on the 4 km Terra and 0.4 on the 8 km one, and a banded iron layer 3 m thick some 5.6 mm/s2 on the 8 km
Terra under it (less the reach's cut). Soil a few metres thick reads a few mm/s2 less, so a body shows as a change from place to place.
Cost: each column's cave and ore cells are kept once worked out (`gravimeter::Cache`, up to 200,000 columns); a first read
works them out on the tick at 1,000 columns a tick (the answer comes some 13 ticks, half a second, later; several presses queue),
a read over cached columns costs under 1 ms (0.94 ms, test build; it was 27 ms every press, and 89 ms summing every cell). From 50 m
off on a 12288 grid (the 8 km planet's k) a 16 x 16 x 6 m hematite body 15 m down turns the bearing on it from all five sides tried,
some 0.15 mm/s2 across, +1.04 over it; plain ground reads 0.000 (`a_body_is_found_from_fifty_metres_on_the_standard_planet`). The felt pull leaves the anomalies out (under a thousandth
of it). Age: Electric, step 3 (ore found by instrument).
Alternatives rejected: a hand tool read each frame on the client (a 27 ms sum; the client holds the cells only near the surface); the
anomaly from rock under a level floor at the instrument (hills and valleys within 48 m swamped any ore by 50 mm/s2 and more); the
physics' own gravity summing cells (a thousandth of the pull, every tick, for nothing felt).
Open: an arrow on the compass to the strongest pull (the line says it in words); ore bodies deeper than 64 m do not show; soil
thicker or thinner than the generator's own does not show (it is the model).

### Fluorite veins [0523, 2026-12-18]
Fluorite (CaF2), for the aluminium smelter's cryolite (items-and-crafting.md, [draft] Cryolite): 80 hydrothermal veins of 200 blocks
on the 4 km planet (320 on the 8 km one), 15 to 80 m down, in any rock of the land's five provinces (no host: the folded belts have
no limestone, and a world of few basins got none), a bleached and quartz-veined halo 2 m out, no sample. Nearest 251 to 1,072 m
from the spawn on eight seeds (ore-budget.md, "Where, from the spawn").
- **Appended kinds.** Ore bodies are placed at load from the seed and each kind's row number, not baked, so a row put between others
  moved every later kind's bodies in old worlds (a half-dug body turned back to rock). A kind added after worlds were made is
  `appended = true` in data/minerals.toml: it comes after every other row (Luna's too), may be any body's crust kind and has no
  window; the rows before keep their numbers, the gossan its index, and every older body its place (`ore::tests::
  an_appended_kind_moves_no_other_kinds_bodies`). An old world gets the fluorite veins in its unedited rock on its next load; the
  bake and its time are unchanged.

### Nothing keeps off the spawn [0524, 2026-12-18]
The developer's call: every ore, cave and biome is placed at random; the only spawn rule is copper gravel loosely near it (its
`near` ring; deep copper keeps its 1 to 3 km ring). `ore::place`'s `fits` lost its keep-out (`SPAWN + a` columns), `caves.rs`
its three (`Probe::off`'s 64 columns, the worms' and walks' 40, the worm starts' 100); the bake, biomes, clutter and landmarks had
none. A kind with no ring passes over the ring kinds' bodies when it checks for overlap, so moving the spawn moves only copper's
bodies (and their gravels and gossans): `ore::tests::only_coppers_ring_follows_the_spawn` moves the spawn onto a lead pocket and
compares every other body and the caves. `caves::CACHE_VERSION` 5 -> 6; the cave walk's time is unchanged (the 8 km planet's
report loads in 9.5 s against 10.3).
- **Findable, not near:** the kinds the ages need were made commoner and less choosy, data only and real geology exaggerated, so
  a playtest is not stuck on an ore: tin 12 -> 40 veins of 600 in any rock (granite before), also basins and rifts; bog iron 30
  -> 60, also under grassland, tundra, savanna, rain and dry forest; coal 10 seams of 110,000 in shale -> 50 of 30,000 in any
  rock of the basins, folded belts and rifts; bauxite 4 of 47,500 -> 50 of 6,000, also dry scrub, grassland and temperate
  forest; lead 20 of 1,750 -> 40 of 1,000; gold 8 veins of 500 at 40 to 150 m in the folded belts -> 60 of 150 at 20 to 100 m,
  also shields, arcs and basins; uranium 3 -> 8; fluorite as above (counts per 4 km planet). Before and after on four seeds
  of each planet: ore-budget.md. `ore::tests::every_world_gets_its_fluorite` checks each such kind lands on three seeds.
- **Old worlds:** their undug bodies and caves move (accepted: old generations may be dropped, the developer 2026-11-30); a
  dug cell stays as the save keeps it.
Replaces: 0160's keep-outs; 0063's and 0158's counts of those kinds (No longer holds).
Open: banded iron stays rare and far by design (the railway's reason), uranium 1.7 to 5.6 km (the EV age).

### Oil: a lens under the seal, on a fold's crest [0526, 2026-12-18]
Oil is an ore kind (`data/minerals.toml` `oil field`, gives `oil`): 12 layers of 8,000 blocks of `oil-bearing limestone` (block 1720,
2,450 kg/m3, rubble 1733) on the 4 km planet, in the basin province only, host limestone. Two new row fields: `seal` (a block) makes a
placed body rise through its host, a layer at a time, until the rock over its top is not the host, and keeps it only if that rock is the
seal (shale): crude migrating up until a cap stops it; `trap` (0..1) keeps a body only where its column's fold (`ore::fold`: the layers'
top over their unfolded datum, a share of the province's fold height) stands at that share or over: an anticline's crest (0.3). It rises no higher than its
depth band's top (40 m under the ground: never just under a thin skin of shale at the surface, the review). So a
field lies at the limestone's top, some 40 to 120 m down (real traps at 1 to 4 km, exaggerated as the landforms are). Placed by its rock
alone: no ring and no keep-out round the spawn (the developer, 2026-12-18: nothing is kept away from the spawn; since 0521's
round no kind has one). Its sample is `bitumen`, tar seeping up over each field (a clutter pick-up); the
prospecting drill names `oil`, the gravimeter reads less over it. The row is an `appended` kind, after fluorite's (a kind's
index seeds its draws and names its bodies, so no other kind moved: the review), so an old world gets its fields in undug rock on
its next load. `report=1` has an `oil` line (budget
96,000 blocks) and its kind's. Placement adds no bake: it runs as the planet loads, as every kind's.
Alternatives rejected: oil as a fluid in the rock's pores (the liquid model holds open cells; a block is the state and the save), pool
bodies of the oil fluid underground (a cave of liquid oil is not how a reservoir is, and would drain into the first bore).

## Luna's rock and ore
(also `bodies-and-orbits.md`, `bake-and-landforms.md` for the rock field itself, ADR 0165.)
- From generation 4 Luna has a rock field and `Body::rock_at` answers there (before 4 it answers `Rock::NONE`).
  `Body::rock_field()` (a map with a rock layer, or Luna's map from generation 4) is what `ore::place`, `caves::make`
  and `caves::systems_of` ask; `Body::rock_body()` names the row whose provinces the field holds. [0166]
- A kind's body is read from its provinces (no `body` key on mineral and cave rows). Terra never runs Luna's rows and
  the reverse. Nothing on Luna depends on her landing point. [0166]
- No sea, no shore, no water table on Luna: `with_map` lays no sea on a Luna map before her caves and ores are made;
  `ore::place` and the cave walks keep their `DRY`/2 m over the sea datum only on a body with a sea (`caves::shore`);
  `caves::water_table` is minus infinity on a body without a sea; a karst kind is not made there. [0166]
- **Luna's minerals** (`data/minerals.toml`, the last three rows). Blocks 220 and 221 are new rows at the end of
  `data/blocks.toml` (rubble 195, 196), picks of grade 1, a speckle pattern, no texture yet. [0166]

  | Kind | Block | Where | Depth | Standard Luna (seed 1) |
  |---|---|---|---|---|
  | ilmenite bed (layer) | ilmenite (220) | mare, host mare basalt | 8 to 30 m | 10 bodies, 57,876 blocks |
  | merrillite pocket (lump) | merrillite (221) | kreep terrane, host kreep | 6 to 16 m | 6 bodies, 2,998 blocks |
  | meteoritic iron (lump) | taenite (1102; before generation 42 iron-nickel, which no tool takes) | highland crust, under the `metal crater` kind, below its 3 m lens | 6 to 9 m | 3 bodies of 12 asked, 907 blocks |

  Ingots on the standard Luna (seed 1): ilmenite 119,970, merrillite 6,320, meteoritic iron 1,932 (the metal craters
  are few, so 3 bodies of 12 asked). [0166]

  Uses (named, no recipes): ilmenite titanium and iron and oxygen when reduced with hydrogen; merrillite thorium and
  the rare earths; iron-nickel nickel and iron. The KREEP block stays the terrane's rock (not counted ore). [0166]
- Luna's lava tubes: a `caves.toml` row; see `caves.md`. [0166]

## Generation number
`world::GENERATION` is **7** (checked in code, `crates/engine/src/world/mod.rs`; `known_generation` takes up to 7 and
refuses 8 with "this world is generation N, this build knows up to M: update the game"). `Body::gen` is set on every
body (before 4 only the home's was). A rule asks `b.gen >= k`; a future rule bumps `GENERATION` and keeps the old
profile for older worlds. [0160, 0165]

| Gen | What it is | What it changed |
|---|---|---|
| 0 | worlds before the mantle (`mantle=0`, a save of version 19 or older, small planets) | the crust only: 192 m, one rock in a layered province, caves and ore of ADR 0063 |
| 1 | the mantle's worlds (ADR 0154, 0158, 0159) | the grid goes down through the mantle; mantle rocks by pressure and heat; diamond; the cave kinds of `data/caves.toml` (lava tube, fissure; the old tube worm is not made on them) |
| 2 | ADR 0160 | basalt flows on the volcanic arcs; round lava tubes; only copper (rings) near the spawn |
| 3 | ADR 0161 | karst (the limestone worm is not made where karst replaces it); `Body::candidate_of` plant check cheaper (same answer) |
| 4 | ADR 0165, 0166 | Luna's rock field; her ore and caves by her rock (0166 redefines generation 4's Luna: no gen-4 world had been handed over); no change to Terra |
| 5 | bodies-and-orbits.md "Mars is a body in the world" | Mars, the third body (a row's `since = 5`, `bodies::of`); Terra and Luna as at 4 |
| 6 | bodies-and-orbits.md "A gas giant, and far bodies as points of light" | the gas giant, the fourth body (`since = 6`; no blocks, no ground); Terra, Luna and Mars generate as at 5 |
| 7 | bodies-and-orbits.md "The giant's icy moon" | the giant's icy moon, the fifth body (`since = 7`; its own bake, map version 301, no rock field, ore or caves); Terra, Luna, Mars and the giant as at 6 |

How it is carried (ADR 0160):
- In the save: `Save::gen: u8`, `VERSION` 21 at the time (a 20's `mantle: bool` is the same one byte: it reads as
  generation 1 with the mantle and 0 without; a 19 or older reads as 0). The save is now version 22 (ADR 0163,
  `Save { bodies, .. }`; see `multiplayer-saves-and-data.md`).
- On the wire: `ToClient::Welcome { id, seed, bodies, blocks, items, gen }`; the client and the bot build their
  world of it; refused when newer than the build (`world::known_generation` on a save read, `Server::from_save`, the
  client's and bot's welcome).
- In recordings: `Ev::Gen(g)` after `Start` for a world from the seed of generation 2 or later (generation 1 still
  writes `Ev::Mantle`); a replay takes it; one from a save: the save says it.
- By argument: `gen=k` on the game, the server and `report=1` (`server::gen_arg`);
  `report=1` prints `gen`.
- A cave row says the generations it is made in (`generations = [least, most]` in `data/caves.toml`); a row's place
  in the file seeds it, so rows are appended and an old row is given an end, never changed.
- The mantle itself stayed on the flag `b.mantle > 0` (the same set of worlds as `gen >= 1`; the comments point at
  `gen`), because that code is locked by hashes.

Locked hashes (`technoape-server report=1 seed=1 planet=6144` `made_hash`):

| `gen` | `made_hash` (Terra) | Source |
|---|---|---|
| 0 (`mantle=0`) | 0926f028ddcd85a7 | 0158, 0159, 0160 |
| 1 | 37b2d1b1006b66f7 | 0159, 0160 (f283474fb9f15012 before the cave kinds, with diamond) |
| 2 | a2ef250b3ed4203a | 0160 |
| 3 | bfb878ce14d32b75 | 0161 |
| 4 | bfb878ce14d32b75 (Terra the same at 3 and 4) | 0165, 0166 |
| 5 (default) | bfb878ce14d32b75 (Terra the same at 3, 4 and 5); Mars's `made_hash` cbf29ce484222325 (nothing made) | Mars |

- `made_hash_crust` (caves and the crust's kinds' bodies on a mantle world): 9b209f3e64fcf265. [0158]
- Luna's `made_hash` (report's, seed 1): gens 0 to 3 c6a367341bda1227 (her baked tubes, no ore); gen 4
  cdd810732c670a46 (and 5). Luna's blocks, small Luna (`luna_blocks_hash`): gens 0 and 3 a22a376de6be21ba; gens 4 and 5
  b0f00158257f21d2. Mars's blocks at generation 5 (`mars_generates_as_locked`, n 832): 3b6b6a314af6caa5. [0166, 0167]
- The giant's icy moon (generation 7): its map seed 1 n 384 32ac890dc737b146, n 1536 7984d03437d95554
  (`bake::icy` `the_map_is_as_it_was_baked`); its blocks at n 384 (`callisto_generates_as_locked`) 4b42aadc955da137;
  its `made_hash` cbf29ce484222325 (nothing made). Every earlier hash unchanged at 7.
- The regression tests `generations_0_and_1_generate_as_before` (extended to 0, 1, 2 by `generations_0_1_and_2_..`
  in ADR 0161) lock caves, ores and rock of the 1536 planet from main's code before each change. [0160, 0161]
- Also held by other ADRs: ADR 0062 (one generated block), 0070 (Luna's bake), 0162 and 0163 (checked: they keep gen
  3 and the same hashes, no new number), 0165 (gen 4), 0167 (the Mars bake: its map is version 201), Mars in the world
  (bodies-and-orbits.md: **generation 5** adds the third body). Grep result: no ADR outside 0160, 0161, 0165 and
  Mars's changes `GENERATION`.
- Old ADR 0063 recorded `made_hash` 8ecb5dadddbbf9b5 (seed 1337, 4 km), and ADR 0138 recorded 2a79455bb6161781 on
  seed 1337; both are earlier numbers of that seed and not locks.
- Saves of version 20 made with the mantle changed under their owners' feet where not dug (the mantle's rocks, the
  crust's floor, the diamond bodies appended to the ledger) with no new version; accepted. [0158]
- Old saves of 0063's time: save version 10 (an older save's edits and water gaps move up by `deep_layers`, test
  `a_save_from_before_the_deep_ground_moves_up`) and map version 5 (`rock` byte per cell; older maps load with none).
  Both have been superseded by later versions (`multiplayer-saves-and-data.md`). Recordings from before the deep
  crust do not replay. [0063]

## Open
- A rule change to rock, caves or ore is a protocol change (the map hash covers the map, not the rules): client and
  server must be one build. [0063, 0095, 0138]
- Rock is not read by `bake::rough` yet (hard rock in steps); indicator plants over bodies (stage 10's third sign) are
  not done; Luna's row stopgaps (`weight_g`, Terra's densities in her `pressure`); no textures for ilmenite and
  merrillite; prospecting across a face's seam; samples into the copper age's recipes; better heads with longer
  `prospect`; a dowsing kit is a separate call; smoothing the heat field to soften mantle boundaries; pressure
  changed by digging, Luna's own g, kimberlite pipes, magma and any use of diamond. [0063, 0138, 0158, 0166]
- Coal seams lose some blocks where valleys cut them (seams are 190 m long at a fixed layer). [0063]
- Cost rows (`docs/perf-debt.md`): the halo's chunk generation (+81 us a chunk near a body, ADR 0096 allows it),
  `Body::rock` 18 ns a mantle cell against 2 ns, the flow noise per arc column; cheaper: the column's boundary radii
  once per tile. [0095, 0158, 0160]

## No longer holds
- The ore spawn keep-out (`fits`, `SPAWN + a`, 8 columns past a body's reach) and the caves' (64 columns for the kinds, 40 for the worms and walk ends, the worm starts 100) [0063,
  0159, 0160]: dropped 2026-12-18 ([draft] Nothing keeps off the spawn).
- 0063's and 0158's counts, hosts and windows of tin, bog iron, coal, bauxite, lead, gold and uranium: [draft] Nothing keeps
  off the spawn.
- Fluorite only in limestone, inserted before diamond (the first [draft] of 2026-12-18): appended, any rock (Fluorite veins).
- A strike answers in bands (traces, some, strong, rich, a mined body's fading) [0138], with a way as coarse as its band [0242], and past
  its range as a faint ring without a depth [0528]: replaced by 0600 Choose the ore you prospect for.
- A pick prospects at its head's range [0138, 0242]: replaced by 0701, A hammer prospects, and the flint pick before there is one.
- The flint pick finds copper, tin, iron and coal of every kind of body [0600, 0701]: replaced by [draft], The flint pick finds copper gravel and bog iron alone.
- A strike hears only the struck face's bodies; a body across the seam is not heard [0138]: replaced by 0242.
- 0063's `made_hash` 8ecb5dadddbbf9b5 as a lock: replaced by the table above.
- 0063's "Luna has no minerals until her own budget" and "the ledger counts the planet only": replaced by 0166.
- 0063's "caves by rock" worms as the only limestone and tube generators: see `caves.md` (0159, 0160, 0161).
- 0063's one exact 192 m crust floor for rock: replaced by 0158 on mantle worlds.
- 0158's "f283474fb9f15012" as the generation-1 hash: replaced by 37b2d1b1006b66f7 once the cave kinds came (0159).

### Clay lies under the sand of every bed (ADR 0736, 2026-12-26)
Claude's call, after a bot found no clay it could wade to within 400 m of one start in nine and 268 m out from another (docs/design/ore-budget.md wants it
under 100 m): from `world::CLAY_BEDS` on the band under a bed of sand or dirt is clay (`Body::bed`), 1 to 4 m down, in the sea's shelf, warm reefs, lakes and
rivers alike. It amends 0086, which laid clay in slow rivers and deep lakes alone. The beds' tops stay as they were, gravel and rock beds are untouched, and an older
world keeps its ground (`clay_lies_under_the_sand_of_every_bed`, `same_ground`). The journal and its goal card say to dig in shallow water,
in words that hold in older worlds too ("often").
Rejected: clay in the start's score (it moves the start away from copper, and the next shore would still have none).

### The first malachite lies near a mild start (ADR 0686, 2026-12-25)
The developer's call ("yeah do 1": the first good copper closer in new worlds, and never a start on cold hills; it amends 0524): from generation 42
(`world::KIND_START`) the first malachite cap lies 150 to 500 m from the start (`near`, `near_since = 42`), and the start is chosen anew when a world is built
(`bake::start::kind`, 0.05 s on the 8 km planet): the bake's own score, less the share of ground within 1 km that is colder than 10 C in the year's mean or
120 m higher, less what lacks of rock for malachite and for lead in their rings (malachite forms in shields, belts and arcs, lead in basins: a start by the edge
of both is best). The rings of such a world are in metres, not columns. In 12 worlds of 8 km the first malachite lay 317 to 2,084 m out, now 213 to 467 m; lead 157 to 623 m, now 127 to 559 m. The map is the
same one, so a world of generation 41 keeps its start, ground and ores to the bit (`same_ground::an_older_world_keeps_its_start`).
Rejected: a new map version for the start (a second map per seed kept for older worlds); malachite in basins too (it would move every copper body); the ring alone
(in a basin it widened to 4 km).

### The first tin, iron and lead lie near the start (ADR 0685, 2026-12-24)
The developer's call ("iron, tin and lead closer to the start in new worlds"; it amends 0524 for these three): from generation 41 (`world::CLOSE_ORES`) the first
tin vein and bog iron lie 150 to 500 m from the spawn and the first lead pocket 200 to 700 m (`near`, `near_since = 41` in `data/minerals.toml`). Where a
kind's rock or biome is not found in its ring the ring doubles, up to eight times its reach: lead's limestone lies in basins alone. Every other
body, and all of copper, coal and the rest, lies by its rock as before; the ground itself is generation 40's. An older world keeps its ores to the bit
(`ore::tests::a_new_worlds_first_iron_tin_and_lead_lie_close`). A bot walked 13 km from bare hands to the first circuit in a generation 40 world, its lead 1.7 km out.
Rejected: another way to choose the spawn (it is scored for its climate, water and gentle ground, and would move by kilometres).
