# Grid and planets

The cube-sphere grid, the conformal warp, 1 m blocks, the planets' sizes and what pulls on a player: gravity and the
player's own orientation. What holds today. Numbers in brackets are the ADRs (`archive/NNNN-*.md`) a decision came
from; INDEX.md lists every number.

## The developer's calls

- **The seams are part of the world** ("the planet's grain"): shown in build mode and on the map, networks turn at
  them, a machine footprint never covers a corner cell. [0003]
- **Blocks are 1 m** (2026-11-11: "make the blocks 1 m", "retrofit everything"): a player is one block wide and two
  tall. [0033] (The 12.5 cm fine cells planned after it were dropped: 0303.)
- **A ledge one block high needs a jump** ("require jump"); the step-up is removed. "Auto jump" is an off-by-default
  setting ("nice for you to use in tests, or players who want"). [0033]
- **The standard planet is 4 km (Terra, 6144 columns), the huge one 8 km (12288).** About 55 % ocean, 3 to 5
  continents plus islands, hills and some mountains, oceans about 25 m deep with shelves (2026-11-10). [0021]
- **A body is simulated once, when the world is made**, and the result belongs to the save; each seed makes its own
  Terra and Luna, one default seed is curated by hand. Live systems made room for: seasons, plants; active
  geology (eruptions, quakes) was not chosen. [0026]
- **Luna is a fixed part of Terra**: 3.7 times smaller, 30 Terra diameters away, so a total eclipse is perfect
  (2026-11-11). [0041, amending 0027]
- **The ape learns by doing and seeing**: nothing is locked, a journal fills in from what happens (the journal part
  amended: every entry readable from the start, 0302 in player-and-feel.md). **Terra has
  animals and hostile creatures** (the developer wants danger and a story in the world). [0027] (also
  plants-and-creatures.md)
- **Gravity belongs to the bodies and the orientation to the player**: gravity rights the player gradually, as hard
  as it pulls; the summed pull of all bodies decides down, not the nearest body; in space full rotation (no pitch
  limit, roll on Q and E); creative flight near a body stays upright like walking. [0024]
- **Terra pulls twice the Earth's** (2026-11-15: "make gravity on terra heavier", then 2x of 1.5x, 2x, 3x); the jump
  stays 1.25 blocks. [0132]
- **The grid is the conformal cube-sphere** (2026-11-15, after walking on the trial: "Make it the grid"): square
  block tops everywhere matter more than blocks shrinking near the 8 corners. New worlds only; old saves keep the
  grid they were made on. [0131] The default from generation 13 (2026-11-24, the developer: make it the default):
  every new world is on it. [0203]
- **Corners are ordinary ground**: nothing is placed on the 8 cube corners. [0136 supersedes the corners lines of
  0003 and 0027] (also vision-and-scope.md)

## The grid

- **Equi-angular cube-sphere** with quad-prism blocks, its face coordinates warped first from generation 13 (the
  conformal warp, below): 6 faces of N x N columns. N = 32 * m * 2^L with a small m (the
  chunks are 32 columns wide and the LOD tree halves the resolution per level, so only such an N lets the tree tile a
  face). N sets the radius, R = N * BLOCK / sqrt(2 pi / 3): N = 6144 gives R = 4245 m, 12288 gives 8488 m. [0003, 0033]
- **Radial layers are geometric** (each BLOCK/R thicker than the one below), so blocks stay cubic at every depth.
  Blocks are always level: gravity is radial and every column runs along the radius. [0003] Where layer 0 lies is
  the floor of the world: 192 m down on a world without the mantle, R/sqrt 2 on a new one (see deep-world.md).
- **Fine cells** are 12.5 cm: the same grid at 8N with 8 sub-layers per block, 512 to a block, so they nest exactly.
  [0003, 0033] The look is 16 texels to a block, a texel 6.25 cm, a fine cell two texels wide (a default, not the
  developer's word: 32 texels would keep the old texel size). [0033]
- **World data:** chunk id = (face, ci, cj, layer); each chunk a regular (i, j, layer) array. Neighbours fold over a
  seam only at chunk borders on a seam; the 3-block corners are one special case. Meshing, palettes and the cellular
  automaton work per face unchanged. The vertex shader maps each vertex's global (face, i, j, layer) to the sphere,
  relative to the camera, so quads and chunks share their corners exactly. [0003]
- **Block size varies** across a face and with height; recipes and units count blocks, never volume in m3. [0003]
  On the equi-angular grid a block top is a 1.09 x 0.77 m rectangle at a face edge's middle and a 60 degree diamond
  near a cube corner. [0131]
- **Player movement and collision** run in the local tangent frame; blocks are not axis-aligned in world space.
  Long straight builds turn at seams; build tools show the seam before the player commits. [0003]
- **Seam and corner rules:** the seams are shown (a faint line in build mode, like chunk borders, and on the map);
  conveyors, pipes and cables keep working across a seam and turn there by the seam's angle; a W x W footprint stamps
  as a regular patch everywhere except it may not cover a corner cell; spawn sits far from every seam. [0003, 0136]
- **Seam-fold cost** is paid only by seam chunks (about 0.5 % of cells at R = 300 m). [0003]

## The conformal warp

The conformal grid is the equi-angular grid with its face coordinates warped first. [0131]

    a = (i - n/2) / (n/2),  b = (j - n/2) / (n/2)          // -1..1 across the face
    (a', b') = (a, b) + w * table(a, b)                     // w: 0 today's grid, 1 conformal
    dir = normalize(N + S tan(a' pi/4) + T tan(b' pi/4))    // the equi-angular formula on (a', b')

- `table` is a 193 x 193 lattice of (da, db) f32 pairs, `crates/engine/data/warp_table.bin` (made by
  `prototypes/square-blocks/warp_table.py`), bilinear between its points, the same for every face and planet size.
  It is symmetric under the square's 8 symmetries with da = 0 on a = +-1, so two faces lay a shared edge on the same
  points. CPU and GPU evaluate it on |a|, |b| and put the signs back (`warp.rs::at`, the shader's `warp_at`).
- `engine::warp`: `at`, `warp`, `unwarp` (Newton from one fixed-point step, to 1e-14 of a face). The shader takes
  one fixed-point step and 3 Newton steps (two leave 1.4 columns near a corner; three under 0.005 of a column). The
  table is an rg32float texture at group 0 binding 18; the strength is the body uniform's `rot0.w`.
- `Body::warp: f64` (not a process global, tests run in parallel), set by `World::of_sources` before the body gets
  its map: the generation's (`world::grid_warp`), or a test's `warp` on a world of an earlier one. `Body::dir` warps first, `Body::locate` unwarps after, both
  skipping the table at 0 (0 is the old grid to the bit). `Body::warp_col` / `unwarp_col` convert between block
  columns and the equi-angular grid's columns.
- **The land stays where it is:** every map lookup reads the map at `warp_col` of the column (it read by face column
  before, which would slide the land by up to 0.13 of a face); map cells turned into block columns go through
  `unwarp_col`. What moves with the block lattice: plant spots, biome patches, clutter, caves and ore bodies.
- **Prices:** blocks under 0.75 m on 2.3 % of the ground (within about 450 m of a corner), under 0.5 m on 0.1 %
  (within about 90 m); the last 32 columns before a corner are 0.26-0.32 m with up to 18 degrees of skew. Block tops
  stretched over 1.1 to 1 on 72.7 % of the ground on the old grid and 0.0 % conformal.
- **Left unwarped on purpose:** the bake's own grid (`bake/grid.rs`, `bake/rivers.rs`), the clouds (`clouds.wgsl`
  `cl_locate`), the weather and air grid (`weather.rs`, `bake/air.rs`): each has its own equi-angular map by
  direction. The globe map reads the bake grid.

### A column's width by the warp's slope; the last Newton step unchecked [draft, 2026-12-21]
The physics asks at every box how wide the columns are there (`half_widths`): `Body::col_wide` gives it from the warp's own
derivatives, where four `dir`s half a column off were taken before. The same to 1e-5: over one of the table's lines, where the
slope jumps (up to 6 % by a cube corner) and a box would grow into the wall it touches, the `dir`s are still taken. `warp::unwarp` stops after a step from within 1e-9 instead of
working its answer out once more to see that it is within 1e-14. A step 7.5 -> 6.3 us; `locate` 144 -> 121 ns. Moves differ from
before in their last bits, so a recording made before plays on its own way.

### The generation carries the grid [0203, 2026-11-24]
Generation 13 (`world::CONFORMAL`, the newest) is generation 12 with every body on the conformal grid (warp 1);
every earlier generation keeps the equi-angular grid (warp 0) to the bit, so old saves, their recordings and hashes
stay as they were. The warp follows from the generation wherever a world is built from it (`World::of_sources`:
a new world, a save's load, a client's or bot's welcome, the soak's bots, a replay, `report=1`), because a save
already stores its generation and the welcome already says it: no save field, no wire message, no argument. The
trial's `warp=` (client, server, bot) and its `save=0` asserts are gone; `gen=12` makes a new world on the old grid
to compare. The developer's call (the default, 2026-11-24); keeping the old grid for old saves is the routine part.
Alternatives rejected: a warp field in the save and the welcome (a second number saying what the generation says).
Replaces: 0131's trial limits (`warp=` by hand, `save=0`) and its open item (making it the default).
**Metres and columns** (the review of this step): a column is no longer about a metre everywhere, so what is
sized in metres is counted in the columns of its place, by `Body::col_m`: a crater's rim and lake, and a cave's
reach sideways (its height stays in layers). The player's box past a face edge is met point by point, every 0.2 m,
since the columns over a seam are not this face's lattice carried on. Known and left, all small near the 8 corners
and right elsewhere: ranges counted in columns reach less far there (the fluid lamps' span, the sea's horizon cap,
snow's live square of 16, a volcano's chamber heat against its hollow), the aquifer's cell spacing is a column
count taken as metres (seep rates follow the column's width), and a river's tilt in the water shader uses the
face's axes, not the warped tangents. A cave tube's cross-section test stays on generation 12: a tube's 8th
station fails on some seeds on either grid (seed 5 on 13, seed 6 on 12), a fault of the cave walk, open.

## Planets and their sizes

- **Standard planet** `planet=6144` (R = 4245 m; the client, the server and the benchmarks' `small` series), `huge`
  12288 (R = 8488 m), `base` 768, the comparable small planet. The columns per face edge halved with 1 m blocks;
  the planets keep their size in metres. [0021, 0033]
- **Luna** is `size = 3.7` in `data/bodies.toml`: the columns come from Terra's, n / 3.7 up to the next 32
  (`bodies::columns`): 1664 under 6144. [0041, amending 0027] `moon=` overrides it; a save keeps the `moon_n` it was
  made with.
- **Sea level** is 4 m under the radius (ADR 0020), snapped to 1/8 block under a layer top, so a block at the
  waterline stands 6 cm out of the water instead of flickering through it. [0021, 0067]
- **Ocean share** is 55 % (the bake's `ocean_share`, 0.55). 55 % of the planet is sea that costs nothing until
  someone touches it (ADR 0020). [0021]
- **Walking round the standard planet takes about 103 min**, so boats, flight and rails are needed early; a body's
  grid ends at its build headroom, so nothing can be built in high orbit. [0021] (roadmap items)
- **The far sea:** a coarse sea cell that is solid draws its water one layer over the cell's top; merged sea quads
  stay within about 90 m (a flat quad 2 km wide sags 120 m under the sphere). [0021] (also streaming-and-meshing.md;
  the sea's quads are meshed at its level)
- **A world keeps the bake it was made with**; generator changes only affect new worlds. [0026]

### New worlds are the 8 km Terra or the 16 km giant [0265, 2026-11-27]
A new world has two sizes (the developer, 2026-11-27): Terra of 8 km, 12288 columns a face edge (the title's choice, and
what `run=play` and a new dedicated server make without `planet=`: `bodies::NEW_TERRA`), and "giant Terra" of 16 km,
24576, on the title's new-world page since ADR 0267 fixed its stall (below).
The 1, 2 and 4 km planets are no longer offered: under the wind by its forces (ADR 0264) the 4 km planet's north pole
ran a year of 11 C and lost its ice cap, the 8 km one's held.
- Old worlds load as they were: a save carries its own sizes (`Save::bodies`), so a 4 km world (or any) loads from the
  title's list, named by its radius, and carries on with the bands of its generation. `planet=` still makes a world of
  any size (the tests', the benchmarks').
- The measured runs (`run=stand|fly|orbit|...`, the gate, the views, `tests/perf/baseline.json`) and the tests keep the
  4 km planet, `BODIES[0].n`, against which the other bodies' sizes are stated.
- The 16 km planet: its bake took 972 s on the play build (once a seed; the 8 km one 360 s beside a test run); a quick stand
  (seed 933105400) held 6,544 MB of RAM and 817 of VRAM, but its frames took 166 ms (p99 215), the frame thread choosing
  chunks for 164 of them: playable only once that is fixed (a bug by principle 8, the renderer's lane). The 8 km planet's
  quick stand: 3.6 ms frames (p99 4.5), 1,695 MB of RAM. Fixed by ADR 0267: 3.3 ms frames (p99 4.2), 3,714 MB.

### A body's columns kept to six significant bits [0267, 2026-11-27]
A body sized from the home (`size_columns`: a row's `size` times smaller) has the nearest whole number of chunks a
face edge rounded to six significant bits, an odd part of at most 63, so the chunk tree tiles a face edge in at most
63 roots (`root_level` is the chunk count's trailing zeros). The nearest whole number alone gave the 16 km Terra's
Mars 13280 columns, 415 chunks, odd: root level 0 and 218 million root keys, which every walk of the streamer filtered
(the 164 ms a frame of ADR 0265's stall) and which held some 3.5 GB of RAM. Mars there is now 13312 (13 x 1024); no
other body on any planet from 768 to 12288 columns changes (`every_body_tiles_into_few_roots`), so no other bake or
save does. The 16 km quick stand (seed 933105400): select 163 -> 0.1 ms, frames 165 -> 3.3 ms (p99 4.2), RAM 6,575 ->
3,714 MB, loaded in 60 -> 13 s.
Alternatives rejected: roots built lazily or a root level of its own for odd sizes (the tree, the far summary and the
water keys all assume a root tiles its face in whole chunks of 2^root_level); leaving Mars's size and fixing the walk
alone (the keys' RAM stays).
Open: a world made at 24576 before this keeps its 13280 Mars (a save keeps its columns); `planet=` and `moon=` are
taken as given, so an odd one still makes many roots.

## Bodies are simulated once (the direction)

- At world creation the server runs plates, uplift, erosion, rivers, climate and geology over a coarse map of the
  whole body, saves it and sends it to clients; blocks take their detail from the map. The bake runs on the
  cube-sphere's coarse levels, only the server bakes (deterministic on one machine, not bit-equal across machines),
  rivers are lines beside the grid, the climate stage runs the air model of ADR 0010. [0026]
- A block is a function of column and layer (rock layers, caves, ore) read through one shared function by the mesher,
  the physics and the water. Real rocks and minerals: granite, basalt, limestone; ores as minerals in the rock that
  forms them. [0026] (also bake-and-landforms.md, rock-minerals-and-ore.md)

## Gravity

- **G is 19.62 m/s2** (`interior::G`, `phys::G`): the felt pull, the Earth's twice. [0132] Every body's pull follows
  from its mass (see deep-world.md "A body's interior"): the first body (Terra) pulls G at its radius whatever its
  size, another body k M / R2. Luna, of Terra's makeup and 3.7 times smaller, pulls 5.3 m/s2, 3.7 times less. [0041,
  0162, amending 0037]
- **Jump:** one push everywhere, `phys::JUMP` = 6.84 m/s: 1.25 m on Terra at any planet size, about 4.4 to 4.7 m on
  Luna. [0037, 0132]
- **Fall damage** stays a point a metre fallen (written in metres of a Terra fall): the free landing is 10.8 m/s and
  30 m/s kills from full. **Falling blocks** use `interior::G` (`fall::due`: 6 m in 16 ticks). [0132]
- **Left on the Earth's 9.81 on purpose:** the particles (`fx.rs`, every row of `data/effects.toml` tuned by eye
  against it) and the liquid simulation's flow cap (`liquid.rs`). [0132]
- **Gravity is the sum of every body's pull**, each towards where it is now, in whichever frame the position is
  written (`World::gravity`), so the hand-over between frames changes nothing. Up is against the sum. [0024]
- **Near a moon only the tide is left:** inside a moon's frame the pull of the planet at the moon's centre is
  subtracted, fading out from half to 0.97 of the moon's sphere of influence, so gravity is the same either side of
  the hand-over; a body that circles the sun falls round nothing that pulls. [0037, 0163]
- **Depth:** the pull inside a body follows its interior (rises through the mantle to about 1.135 g at R/sqrt 2,
  falls evenly to zero at the centre); above the surface the square law fades it. [0037 replaced by 0154, 0162]

## The player's own orientation

- `Player::up` beside `Player::fwd`: each step the body's up turns towards the pull's up at `RIGHT` x (pull / G)2
  rad/s, `RIGHT` = 3 (`phys.rs`). While standing, or within `NEAR` (1500 m) of a surface when flying or when the pull is under `FREE_G`, it is held
  at `HOLD` = 8 rad/s: exact while walking, a smooth turn of a few tenths of a second when coming in tilted. Nothing
  snaps. (Falling was left out until bug 2026-11-21_18-02-54: on a moon under `FREE_G` a block's drop down a shaft
  went free, folded the look down into the body, and the landing swung it level.) [0024]
- **Free rotation** (`phys::free`): out of a hold the mouse's pitch turns the body itself (`Input::tilt`) and Q/E roll
  it (`Input::roll`, 1.5 rad/s), where the pull is under `FREE_G` = G / 9.81 (2 m/s2, not an absolute 1) or gravity
  has not yet righted the body to within 0.1 rad. Otherwise the mouse's pitch is the head's, clamped to +-89 degrees
  over the body's horizon. Going free folds the head's pitch into the body, so the view does not move. [0024, 0037,
  0132]
- **Movement:** flight goes along the body's own axes; walking along the ground's, with the look laid level on it.
  A step that changes frames carries the drawn path and any correction left into the new frame's coordinates. [0024]
- **Saves keep only the look**; a loaded player stands upright on the first step. `Player` and `Input` gained fields
  with serde defaults. Physics depends on the moon's place, so steps are taken at their own time (`Input::t`). [0024]
- Keys of the actions live in `docs/playing.md`. Client and server step the same `phys::step`. [0024, 0037]
- **Open:** how gravity shows in the HUD (which body pulls, how hard); whether walking should keep the feet planted
  while the body still turns upright after a landing. [0024]

## Formats on disk and on the wire

- Save version 4 refused older worlds when the block became 1 m (their cells mean other places). [0033] Later
  versions are in multiplayer-saves-and-data.md; those that change the grid: version 20 added `mantle: bool` (a 19 or
  older reads as false, 0154), version 22 replaced `planet_n, moon_n, map, luna` by `bodies: Vec<(i32, Option<u64>)>`
  (0163). See deep-world.md and bodies-and-orbits.md.
- The warp is in no save and no message: the generation, which both carry, says it. [0131, 0203]
- Recordings (postcard, positional) from before 0024 no longer load. [0024]

## No longer holds

- 0021's choice of sizes for a new world (4 km standard, 8 km huge, and the menu's 1, 2 and 4 km): a new world is the 8 km
  Terra or the 16 km giant, 0265; the 4 km planet stays the measured runs' and the tests'.
- 0003's N = 3072 (1 km planet), 1536 (benchmark) and 512 (moon), the 0.5 m mean block, 12.5 cm cells at 4N with 4
  sub-layers, "layer 0 starts at the core 64 m under the nominal surface" and the 0.39-0.55 m block range: replaced
  by 0033's 1 m block and 8N fine cells, and by the floor of deep-world.md.
- 0003's "greedy merging is off": replaced by merging inside a lattice with interpolated corners (0025 I2; see
  streaming-and-meshing.md).
- 0003's corner landmarks (a peak, crater or deep lake on each corner, "what the corner landmarks are" open): dropped
  by 0136. 0027's "the 8 corners hold something made": superseded by 0136.
- 0003's "not taken" conformal cube-sphere: taken by 0131 (the price it named, small blocks near the 8 corners, is
  the one measured above).
- 0021's continent recipe (`Land`, warped low-frequency noise cut at the 55 % quantile, plains, hills, ridged
  mountains, shelf and islands, AMP = 80 m, the spawn as the lattice point nearest the +y pole): replaced by the bake
  (0026, 0043). 0021's moon at 2.83 planet radii: replaced by 0041. 0021's "the moon keeps its old +-30 m hills":
  Luna has her own bake (0070).
- 0021's sizes N = 12288 / 24576 / 1536 as columns per face: halved by 0033 (6144 / 12288 / 768).
- 0024's "the pull is G over all of a body's terrain within AMP of its radius and falls with the square past that":
  replaced by the interior's profile (0154, 0162). 0024's key moves (hammer shape to B, bucket to V): see
  `docs/playing.md`.
- 0026's "land share 45 %" and its plan that 0021's `Land` is replaced: done (the bake). 0026's "no tilt ends with the
  seasons stage": done (0055).
- 0027's Luna at about 1 km (N = 3072, 1,061 m): replaced by 0041 (Terra / 3.7).
- 0033's "a lamp lights 8 m" and its water thresholds in block units: tuning notes, superseded by later lighting
  and water work.
- 0037's gravity of the square root of the radius ratio (Luna 2.0 m/s2), `r` clamped to 0.9 R, `JUMP` 4.87 m/s and
  `FREE_G` 1.0: replaced by 0041 (Luna pulls 3.7 times less), 0154 / 0162 (inside a body), 0132 (G 19.62, JUMP
  6.84, `FREE_G` = G / 9.81).
- 0131's "trial, awaiting the developer": the developer chose it (see the calls), and generation 13 made it the
  default.
- 0131's trial limits (`warp=0..1` on the client, the server and the bot, `save=0` asserted, a remote server's warp
  given by hand) and its open item "making it the default": the generation carries the grid (0203).
