# Streaming and meshing

How chunks are chosen, meshed and drawn at every distance: the LOD walk, flight, the window between worlds, the far
forest, face seams, builds seen from afar, and the mesher's rules for leaves, glass, still models and joined lamps.
What holds today. Numbers in brackets are the ADRs (`archive/NNNN-*.md`) a decision came from; INDEX.md lists every
number. Light and the shader side are in `rendering-and-lighting.md`.

## The developer's calls

- Fast flight must never show holes: "flying quickly now make it so everything goes invisible" (F9 2026-11-11) [0038].
- One process, one window, a loading screen: no swap of windows between title and world (F9 2026-11-11) [0073].
- Creative flight goes up to 10 km/s [0073].
- Lamps next to each other glow as one surface, the frame only on the outer edge (2026-11-13) [0085].
- Fast leaves draw their holes open: "do the shader change here", after bare winter crowns showed as black cubes
  (2026-11-13) [0088].
- Glass is see-through and tinted: "make it a big nice upgrade" [0081].
- A forest must show in the far chunks, and a face seam must not show as a bare strip (F9 2026-11-13) [0100].
- Big builds are seen from afar (bug 2026-11-14_02-01-35; roadmap item) [0109].
- The overseer's call on 0109's far-cell rules, which the developer may overrule: a dig at the middle beats placed
  blocks elsewhere in the cell; a cell needs s counting blocks; a 1-wide tower is drawn one cell wide [0109].

## The LOD walk and the cover

- A coarse chunk covers its children while they load. A child that splits counts as done only when its own children
  are, recursively, and a stand-in draws as deep as the finer chunks go (`Streamer::complete`, `kids_below`,
  `emit_below`). The recursion stops at the first chunk with a mesh [0038 B].
- A child wholly out of view (`Streamer::hidden`) no longer holds its parent as cover in a drawing walk. A frame that
  only culls marks the streamer dirty, so frames walk again until the hidden child's mesh is in [0073].
- `Streamer::too_coarse` counts drawn, visible chunks the split rule would split. A run's JSON has `coarse_slow_s`,
  the longest time it stays non-zero while the camera moves under 20 m/s; the gate fails a benchmark run over 1 s
  [0073].
- Tests: `a_fast_flight_never_leaves_a_hole_where_a_coarse_chunk_was_drawn` (flies 6 s at 1000 m/s, 200 m up, meshing
  slower than the flight; 96 holes before, none after) [0038 B]; the cover case and a scripted fast flight that
  settles at its level [0073].
- Accepted: ray-traced shadows lose the parent as a caster where a hidden child is not meshed yet; the shadow pops in
  when the child lands [0073].

### The walk's ceiling: no slots in the air [0344, 2026-12-01]
The walk passes over any chunk wholly above its footprint's ceiling (its lowest cell's padding too), as over one out of
the streamed layers, unless it holds an edited level-0 chunk (`Streamer::in_band`, `edited`). The ceiling
(`Body::ceiling`, `world/ceiling.rs`) is a layer per chunk footprint at every level: on a baked map the highest cell
within two of the footprint (a lake at its level, the sea at 0) plus `MARGIN` (24 m and the tallest plant), each
level the max of the four under it; with no map, generation's own bound (radius + AMP). Every height tile a worker
builds raises its footprint and those over it to its ground and plants plus 4 m (`CEILING_RAISED` counts it), so an
estimate that was low mends itself at the next walk. Made off the frame thread with a lazy body's map (`loader`),
at a streamer's start for the rest. Why: the LOD report's item 3; at detail 8 a walk made tens of thousands of slots
in the air over the ground and meshed them all as empty (the row "Taller mountains" of `docs/perf-debt.md`).
Tests: `the_walk_makes_no_slots_over_the_ground` (the same chunks drawn, slots about halved on a baked map),
`a_block_placed_high_over_the_ground_is_drawn`, `the_map_ceiling_holds_the_built_tiles` (2,040 tiles of the 512
planet at levels 0-3, none over; 13 layers to spare at the closest).
Alternatives rejected: a ceiling learned from built tiles alone (a coarse tile's mean heights do not bound the finer
levels' peaks); a floor under the ground the same way (left: caves and ores under it, `Open`).

## Flight

- `phys::FLY_MAX` is 10 000 m/s; the wheel reaches it (its steps are a factor per notch). No server check limits
  speed [0073].
- Over a body's top layer (radius + `AMP` + `BUILD_HEADROOM`, plus the step's length, with 1 m margin) a flying step
  is one move; near the ground the 0.25 m substeps stay. Client and server differ only by rounding at the switch
  [0073].
- The `fly:<m/s>` act scripts flights [0073].

## One window, loading screen

- `main` makes one event loop for the program; the title and each world are sessions run on it
  (`run_app_on_demand`). The next session takes the window (`App::carried`), sets fullscreen, frame and size from its
  settings and makes its own GPU state after the old one is dropped. Each world still gets a fresh server, world,
  streamer and GPU state [0073].
- Until a world is in, play draws a loading screen: the chunks still missing against the most there were ("Loading
  the world: N chunks to go", dark, a green bar). The bake's and the map download's bars stay on the title [0073].
- Statics (sizes, the audio folder, the bake caches, the contrast flag, `sound_dir=` as a `OnceLock`) carry from one
  world to the next. Off-screen runs print one JSON line per session [0073].
- (also player-and-feel) The outline's Accessibility row **Outline colours: moving | still** (`outline_colours`, bit 16
  of `opt.x`) holds the hues where they are; "still" keeps the rainbow, frozen [0073].

### No console window; boot loading screen; F1 console [0281, 2026-11-28]
The developer's call (2026-11-28): a double-click gives one window, from the start to the title to the world, with
loading screens and no console beside it. `technoape.exe` is a windows-subsystem program
(`#![windows_subsystem = "windows"]`): the cmd window that opened beside it was the console subsystem's. At its start
`console::attach` hands a terminal that started it (cmd, PowerShell) its output with `AttachConsole(ATTACH_PARENT_PROCESS)`;
a pipe or file the starter set (Git Bash's `| head`, `> x.json`, the tools and the gate) is left as it is, so every
JSON line still arrives. With no terminal and nowhere to write (a double-click) stdout and stderr become pipes read
into a ring of 2,000 lines, which **F1** (the Console key, rebindable, Keys page) shows over the world or any menu,
scrolled by the wheel, closed by F1 or Esc. A played session on screen does its slow start (the planet baked or read
from the disk, the server made, the maps fetched) on a worker while `boot::wait` pumps the event loop and paints
`hud::loading` (stage and share from the bake's progress, Quit) on the CPU into the window with GDI, the window made
there and carried into the game; before, that time had no window at all (the title's first start baked its planet
behind the console) or a window that stopped answering. Measured runs start as before; `boot=1` takes the boot way
off-screen to check it.
Alternatives rejected: keeping the console subsystem and `FreeConsole` at the start (a console flashes open and shut,
the thing asked away); a second wgpu device for the boot screen (a second device and surface on the window, made and
dropped every session); teeing stdout to the ring when a terminal or pipe is set (lines in flight lost at a
`process::exit`).
Open: started from cmd or PowerShell the prompt returns at once (a windowed program is not waited for), and its output
comes in under it.

### The title stands on the 500 m planet [0282, 2026-11-28]
The developer's call (2026-11-28): the title menu's own world is `planet=768` (the join's title already was), not the
8 km Terra: its first start bakes in about 24 s under the boot loading screen, not some 3 minutes (a 1 km planet took
112 s, no gain). From 1.7 km over its air the small disc is small, so the title's look is at most 1.1 limb angles off
its centre: the whole planet beside the menu. The 8 km planet's framing is unchanged (that bound does not bite there).

## Fixed-view determinism (also process-gate-and-performance)

- A shot holds the sky's clock at `time=` (`bench::sky_time`); `Gi::drop_history` (called at load) restarts the
  bounce frame counter. Every fixed view runs under `weather=clear`, and a shot shows the newest weather map whole
  [0073].
- A shot fires at exactly 400 frames after loading and waits up to 180 s for the whole world (a run 60 s);
  `views.sh` kills one at 240 s [0073].
- Left: water's ripples run on the process's clock (`sun.w`), so a view of a flowing river would vary [0073].

## Far chunks: forest, seams

- (also grid-and-planets) **Plants over face seams.** `Body::candidate` takes any foot inside its face. A column
  within `REACH` (6) columns of an edge also reads the neighbouring faces' spots, located by `unfold` (the inverse of
  `fold`). `plants_with(face, i, j, cand)` reads faces in index order, so both sides of a seam pick the same plant.
  Round a cube corner `unfold` does not reach, so a crown is cut at the corner's diagonal (eight corners). Clutter
  (`clutter::ground_under`) lies up to the edge; the river check reads across a seam through `fold` [0100].
- **Far forest** (`world.rs`, `build_tile` for level > 0): in a coarse tile the canopy is the ground. The trees
  (plants with a trunk) at the coarse column's middle (level 1) or its four quarter points (level 2 and up) are read
  with `plants_with` and the same spot cache as level 0; the highest top, if over the coarse ground, becomes the
  column's height and its block the column's three materials (rock none) at levels 1 and 2 (from level 3 its block
  tops the ground, see below). A column whose middle is under water keeps
  its ground. The work is on the workers [0100].
- The canopy is a ground, not leaves: from far off a forest edge is a 10-20 m step, its sides leaves to the ground
  [0100].
- (also plants-and-creatures) `herds::stand_clear` is `stand` whose whole box is clear (`phys::blocked`); herd
  generation and drift use it and try their next spot otherwise. `stand` is unchanged (`move_on`'s climb-out and
  `/spawn <x> live` use it) [0100].
- The bake and `saves/bakes/` are unchanged by this; saves' edits win over trees along seams [0100].

### The far canopy lies on its ground from 8 m cells [0305, 2026-11-30]
From far chunk level 3 (`heights::FLAT_CANOPY`, cells 8 blocks tall) a forest's canopy is the top block of its own
ground: the leaves of the highest tree found replace the column's top material, its height and the two under it stay
the ground's. Levels 1 and 2 keep the raised canopy of [0100]. A crown (10-20 m) is lower than such a cell, so each
column rounded to one cell over its ground or none, and from orbit a forest was a field of lone cubes with dark sides
(bug 2026-11-29_15-19-14, "the LODs are still ugly").
Replaces: 0100's raised canopy at level 3 and up.
Open: the colour speckle left (leaf tops against bare ground, column by column, where the four points disagree) and
the grassland's flat saturated green from orbit; the 10-20 m step where a level 2 chunk's raised canopy meets
a level 3 chunk's flat one (not seen at 150 m over forest, out/wl/ring150_0.png; watch it in flight).

### A far cell by what its area holds: far colour [0352, 2026-12-02]
On by default (the developer's word, 2026-12-02; any run's `farcolour=0` the rules before, `world::FAR_COVER`): a
cell from level 3 up (`FLAT_CANOPY`) is coloured by its whole area, not by one point of it, and a tree of levels 1
and 2 is its own blocks:
- **It stays its ground and carries its canopy.** Sixteen points in it (four a side) are asked for a crown: how many
  lie under leaves is its cover, 1..=15, in the four bits over the block's 12 (a quad's bits 20-23, by `mesh::id_bits`;
  the mesher is not touched and cells of unlike cover do not merge); the commonest of those leaves goes as its place
  among the cutout blocks + 1 (`blocks::Registry::cutouts`, 255 at most) in a byte a column (`HeightTile::leaf`), put
  on the quads after meshing (`mesh::leaves_onto`, bits 24-31, free above level 0; only quads of the column's own top
  cell, cover and all; a quad over unlike columns is cut into one a column).
- **Its ground is its biome's commonest block** (`Biome::top_far`: the largest share of patches and ground, the
  ground's own on a tie; the snow line as before), not the 3 m patch its sample point fell in. Under no canopy the
  same byte names the next commonest block and its share (`Biome::far_patch`, `Rows::far_code`: its place in
  `Rows::far_patches` + 1 in the high four bits, 15 at most, sixteenths in the low).
- **The shader mixes** (`canopy_mix`, after `ground_tint`, which takes any green top for meadow): ground and the
  leaves' colour by the cover, the leaves as the mean of four points of the season's stagger (a far cell holds many
  trees); or, on a top face under no canopy, the ground and the other block's one colour by its share. The lists are
  in the look rows' last word (`Look.leaf`: row k the k-th cutout block, row 256 + k the k-th patch block). A ray's
  hit on such a cell throws back the same mix (shader_light.wgsl).
- **At levels 1 and 2 a tree is its own blocks, counted** (replacing [0100]'s raised canopy there): the ground keeps its height and block, and the tile lists (`HeightTile::plants`, which `generate`
  already stamps into a chunk's cells at any level) the 2 m or 4 m cells that are half full or more of the
  level-0 trees' wood and leaves over their columns, or a quarter full of wood, each as what it holds most of (more of a crown counts since 2026-12-23, see below). So
  a crown hangs over air, a trunk alone is a cell at 2 m and none at 4 m (only a trunk of 2 x 2 is one), and a
  column a trunk stands in whose cells are all thinner keeps its fullest cell of leaves; under a trunk's cell its
  foot's cell is wood too, however thin; a cutout block that is its own trunk (a reed) counts as leaves. The trees keep their
  volume (1.22 and 1.30 of it on the test planet; the raised canopy made every tree a prism of leaves from the
  ground up, a 4 m one as wide as the widest of four points). By column, so two tiles agree on shared columns.
Why: bug 2026-11-29_15-19-14, what [0305] left open, and the developer on 2026-12-02 of the band from 150 to 400 m:
"those tree LODs are still quite ugly". By experiment (prototypes/far-colour/README.md) the
speckle of a far forest was, in order: the season's stagger read once a far cell; the species of the highest crown of
four points flipping cell by cell; and the ground's patches (a cold forest is 15 % snow in 3 m patches, so 15 % of
its far cells were all snow). The cover alone changed nothing visible.
Alternatives rejected: the commonest leaves of the whole tile (calm, but every forest the same kind); the cover
averaged with the eight cells around (little change); a cell of the first flat level standing one cell over its
ground where the 16 m cell holding it is half under crowns (built with its test, filmed 150 m and 400 m up: about
3,000 of 1.4 million pixels changed, the level starts too far out at the default detail; taken out).
Replaces: 0100's raised canopy at levels 1 and 2; 0305's leaves in the ground's place from level 3 (its flat canopy
stays).
Amended 2026-12-23 (bug 2026-12-23_14-26-43, "tree also ugly lod"): a spruce's tiers are one or two blocks thick, so
half a cell was seldom full: at 2 m it was a bare pole banded with wood, at 4 m cubes in the air. Now a 2 m cell also
counts with leaves in two of its four columns (a willow's strand hangs in one), and a cell with a trunk in it from a sixteenth, always as leaves; at 2 m a trunk's foot
(three blocks of wood in its column) is also put under leaves. The trees are 1.59 and 1.65 of their volume. A far cell's leaves take their one colour in
patches of a quarter cell, 0.65 to 1.35 of it (`texels_under`), as mottled as the painting is from there, and
even where a patch is smaller than a pixel. A spruce of the 4 m level is still a square column, with little taper. Cost:
docs/perf-debt.md.
Open: the tile cache has no key for the argument, so a setting must drop the tiles; one patch a cell and
none under a canopy; a plant topped by something else than leaves (a cactus) has no far colour; a far leaf cell has
no holes, and where the 4 m level meets the flat 8 m one a forest still loses its
thickness; the counted trees' job time (docs/perf-debt.md).

## Builds seen from afar

A coarse cell (edge s blocks, s = 2^level) shows, from the edits inside it [0109]:
- the edit at its middle, a placed block or a dig (a model block there counts as no edit);
- else, once the cell holds at least s counting blocks, the most common of them, a tie to the lower id;
- else the generated cell.

Only opaque blocks that are not models count (`far_counts`): glass and cutouts never colour a far cell, and
`hide_models` never turns a far ground cell to air. A removed tower leaves air edits only, which do not count, so it
disappears. A 1-wide tower is drawn as wide as one cell of its level (2 m at level 1, 16 m at level 4); its top cell
may hold fewer than s and is left out [0109].

The structure [0109]:
- `World::far` holds, per chunk of every level, the cells' sums and an `Arc<FxMap<cell, block>>` of what each shows
  (level 0: the edits themselves). `set_block` and `put_edit` update one cell a level (about 12 levels on the 4 km
  planet); the picks map is copied on write only when a mesh job still holds it.
- It is the client's: `World::far` is an `Option` the client opens (`open_far`, which also builds it from a loaded
  world's edits). The server keeps none; without it `edits_for` reads level 0 from the edits and coarse levels see no
  edits. The state hash is the same with or without it.
- `Streamer::dispatch` takes `far_snap` (the picks of the chunk, its 26 neighbours and, at a seam, the neighbouring
  face's chunks); the worker gathers them (`FarSnap::edits`), hides models and holds gliding cells. The seam strips
  read the neighbouring face's picks.
- `stream::sampling` names the coarse cell that holds the block at the levels asked; a cell off its chunk's sides
  names only its own chunk. `far_edit` keeps per edited block the levels whose pick its last edit changed;
  `touch_block` asks `sampling` for those and level 0 only (`World::far_levels`; all levels when it does not know,
  as after a take-back). A slot loaded but not drawn is not meshed for an edit: only a walk or cull that draws it
  requests the job.
- The result does not depend on the order edits come in or on loading (`open_far` after loading gives the same
  summary).
- Far lamps: a far cell whose block is a lamp is drawn with the lamp's material, and the emissive path (`looks[m].info`
  bit 24, `terrain_lit`) shows its glow. Its light on the ground is not drawn: lamp light reads only the lamps near
  the camera (`LAMP_R` 24 m).
- Cost: about 1 us an edited cell in `set_block` on the client; a 236k-edit load 0.2 s more; memory for the summary
  some tens of MB for 236k edits. One edit's dispatch is about 25 us. Server pays nothing. Not changed: save format,
  wire, old saves.
- Done for builds on a body's grid; builds in free space are not [0109].

## The mesher's rules

- **Cut modes** (`mesh::Cut`) [0088, 0069]: `Solid` (coarse levels: the old mesher; a cutout block is one colour),
  `Shell` (fast leaves on level 0), `Full` (fancy leaves). Culling reads one bit per block id (`mesh::CUT`).
  - `Shell` culls a cutout block's face against a cutout block (a crown has no inner faces) and keeps an opaque
    block's face behind one (the ground under a shrub, a trunk in its crown).
  - `Full` culls a cutout face only against an opaque neighbour.
  - Cutout quads go last among the land quads (`Mesh::cut`) in both. A chunk with no cutout block is the old mesher
    bit for bit. Tests hold each mode to a face-by-face reference (`faces_are_culled_only_against_opaque_neighbours`).
  - The ray split travels with the mesh (`Mesh::ray_cut`, `DrawChunk::ray_cut`), so a chunk meshed before a change of
    the Leaves setting agrees with its BLAS [0088].
  - `meshbench` measures `Shell`; its numbers do not compare with older ones [0088].
- **Glass** [0081]: a glass face is culled against an opaque block or the same glass block (a wall has no inner
  faces); never against other glass kinds. Glass quads go last among the land quads, after the cutout ones
  (`Mesh::glass`), with either Leaves setting. A chunk with no block seen through runs the old loops plus one bit
  test per solid cell (`SEE`); one with glass or fancy cutout blocks makes a second pass for the opaque and glass
  columns. Far levels draw glass in its one colour at alpha 0.45.
- **Still models in the chunk** [0068, 0081]: what does not move is put in the chunk's mesh. A still model's quad is 8
  bytes, as a terrain quad: each box face is one quad of dir 7 (no block face has it) with the cell, a turn in
  sixteenths, a place in the cell, a flag bit, and an index into the **face table** (origin, two edges, the face's
  painting rectangle: 48 bytes per model face, held once). Nothing else is stored per placed model. Still quads lie
  after the glass and before the water (`Mesh::still`). They are in no BLAS, so they cast no shadow and hold no
  light. The face table and paintings are bindings 16 and 17, read once at the start.
- **Joined lamps** [0085]: `joins = true` on a block row (lamp, blue lamp; `blocks::Def::joins`). The quad's high word
  is `id_bits(id) | ao8 << 8 | join4 << 24` (the id at 0-7 and 16-19, the sides at 24-27 since "Block ids past 255",
  multiplayer-saves-and-data.md); `join_sides` sets bits 0..3 (u-, u+, v-, v+) where the in-plane neighbour
  is the same block and the cell in front of it does not hide its face by the mesher's own culling rule (air, glass,
  fancy cutout blocks). `join_bits` also sets bits 20-23, the corners (u, v at u + 2v) whose two sides are joined and
  whose diagonal is open. Faces of the same bits merge; coarse levels carry none (their bits 20-31 are the canopy's, and a
  roof of lamps there took a patch's colour) and merge as any block [draft, 2026-12-23, "Casings join" in
  rendering-and-lighting.md].
- **Ambient occlusion** is per corner in the mesher: two sides and the diagonal, 2 bits a corner in the quad's spare
  high bits; greedy merging joins only open faces [0022].
- Clutter default: 1 per 4 columns of its ground, on level-0 chunks (the range follows Detail); every column as the
  "many" setting. Clutter is not in the BLAS; a block row's lone model or machine may be [0068]. The scan should read
  the mesher's occupancy bits instead of every cell (open) [0068].
- Block-light and mesh CPU: the mesher costs nothing extra without glass (`mesh_cut` looks at kinds only where glass
  can be); a joining test costs about 1.4 us a chunk (2 %) [0081, 0085].

## Open

- The walk's floor: chunks wholly under the lowest ground with no cave, ore or edit are solid and draw nothing,
  yet the walk recurses into them (the mantle's row of `docs/perf-debt.md`) [the walk's ceiling, 0344].
- Whether to skip `leaf_hole` when no cutout pipeline draws (fast is not quite free on the GPU: +0.32 ms p50
  standing) [0069].
- A 1-wide far tower stays as wide as a cell; a far lamp lights nothing on the ground [0109].

## No longer holds

- 0100's raised canopy at far level 3 and up (a column as tall as its highest tree top): the leaves top the ground
  there [draft, the far canopy lies on its ground].
- 0038 A's window hand-over between processes (`sys::wait_shown`, `shown=<file>`, the old window waiting 5 s then
  30 s): replaced by 0073's one process and one window.
- 0068's "fancy leaves are the default": replaced by 0069 (fast is the default; fancy is the Leaves choice).
- 0068's "coarse levels draw cutout blocks opaque in their mean colour" as the fast leaves' look on level 0: fast
  leaves now draw level 0's `cut` quads through `fs_cut` with open holes [0088]; coarse levels still draw one colour.
- 0069's "fast = the old mesher, opaque, one BLAS geometry" for level 0: now `Cut::Shell` through the cutout pipeline;
  the BLAS keeps one opaque geometry for fast [0088].
- 0069's spike removal of clutter models is moot: still models (0081) are built from 0068's format.
- 0109's first round (choose per cell at mesh time from the edits in `edits_for`): replaced by the kept per-level
  summary.
