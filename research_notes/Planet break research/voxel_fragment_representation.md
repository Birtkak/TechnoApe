# Representing a broken planet in a voxel cube-sphere engine: alternatives to the planar cut + hemisphere remap

Scope note: 15 tool calls of web research (2026-12-02). Primary sources were thin for commercial games: most studios
have not published how they do this. Game claims that come from forums, wikis or press are labelled as such.
Inferences are my reasoning, not sourced facts.

## 1. Alternatives to a planar cap: SDF/CSG cut, Voronoi cells, and a geologically right break face

### Takeaway
The standard method in offline and real-time fracture is **Voronoi (or convex half-space) cells**: each piece is the
intersection of half-spaces, so a single convex cell gives the cut for both the parent (keep the outside of the cell)
and the fragment (keep the inside). A planar cap is the one-cell, one-plane special case of this. Flat cut faces look
artificial everywhere they are used; tools fix this by displacing **only the interior (cut) faces** with noise,
damped to zero at the cell edges so neighbouring pieces still match.

### Cited Findings
- Common practice in games is pre-fracturing models and swapping in precomputed pieces at runtime. Müller, Chentanez
  and Kim (SIGGRAPH 2013) instead fracture at runtime, applying user-defined fracture patterns placed at the impact
  location to a volumetric approximate convex decomposition (VACD), which splits the volume rather than only the
  surface, fast enough for games and with an unlimited number of pieces —
  [SIGGRAPH history: Real Time Dynamic Fracture with VACD](https://history.siggraph.org/?p=108389);
  [paper PDF (SIGGRAPH 2013 disc archive)](https://discmaster.textfiles.com/file/16678/SIGGRAPH%202013%20-%20Disc%203.iso/content/papers/115-0151.pdf)
- Dennis Gustafsson (Smash Hit, later Teardown) carved fractures by slicing every convex shape with **five planes
  "slightly randomized around the point of impact"**, then broke the carved piece up by the same plane-splitting; shapes
  stay convex, so they stay physics-friendly —
  [Voxagon blog: Cracking destruction (2014)](https://blog.voxagon.se/2014/05/13/cracking-destruction.html)
- Houdini's Voronoi Fracture: interior faces are flat planes by default; "Add Interior Detail" replaces them with
  noise-displaced ones, and a **Depth/Noise Ramp keeps noise off the edges so the pieces still line up** —
  [SideFX docs: Voronoi fracture](https://www.sidefx.com/docs/houdini/dyno/voronoifracture.html)
- Practitioner tricks for non-flat breaks: pre-cut the geometry with jagged/noisy planes before the Voronoi pass
  (detail carries into the cells); add noise only to the faces marked "inside" (interior), so pieces do not look cut
  with precision; noising every point destroys the overall shape —
  [SideFX forum: Detailed cracks with Voronoi](https://sidefx.com/forum/post/119657);
  [SideFX forum: Jaggy fracture edges](https://www.sidefx.com/forum/post/118608/)
- Unreal's Dataflow Voronoi Fracture node exposes Perlin noise on cut surfaces (amplitude, frequency, point spacing on
  cut surfaces) — [Epic docs: VoronoiFracture node](https://dev.epicgames.com/documentation/unreal-engine/node-reference/Dataflow/VoronoiFracture)
- Blender geometry-nodes cell fracture: Voronoi cells from points, cut by Mesh Boolean or Convex Hull, with an
  "inside" attribute on every face created by the fracture — the hook to displace only cut faces —
  [Blender Artists: Rough cell fracturing in Geometry Nodes](https://blenderartists.org/t/rough-cell-fracturing-in-geometry-nodes/1596074/2)
- SDF CSG: subtraction and intersection are max()-based; they yield a **bound**, not an exact distance, everywhere
  (fine for inside/outside tests, matters only for ray-marching step sizes or distance-based effects) —
  [Inigo Quilez: interior distance](https://iquilezles.org/articles/interiordistance);
  [Inigo Quilez: distance functions (exact vs bound, operators, plane primitive)](https://iquilezles.org/articles/distfunctions)
- Smooth min/max variants exist (polynomial smin is always <= min) for softened unions/subtractions —
  [Inigo Quilez: smooth minimum](https://iquilezles.org/articles/smin)

### Inferences
- For a blocky 1 m voxel world, an SDF is only needed as an **inside/outside predicate** per block: solid(p) =
  terrain(p) && !cut(p). Quilez's "bound not exact" caveat is irrelevant for that. So "SDF/CSG subtraction" and
  "Voronoi half-spaces" collapse into one cheap thing: a predicate `in_cell(p) = all(dot(p - c_i, n_i) <= d_i + noise(p))`
  over a handful of planes.
- The planar cap `Cut {dir, depth}` is literally a Voronoi cell with one plane and no noise. Generalising it to
  `Cut { planes: [Plane; k], noise }` (a convex cell, optionally noise-displaced with a ramp to zero near the planet
  surface/edges) costs k dot products per block query and covers caps, wedges and Voronoi shards with one code path.
  This is the "one general mechanism" the developer wants, at near-zero extra CPU.
- Noise on the cut face: displace the plane offset by 3D noise evaluated in **world/parent coordinates**, and use
  the same function for parent and fragment, so the two broken faces are exact complements (they would fit back
  together). Houdini's edge ramp maps to: fade noise amplitude near the cell's other planes so cell corners stay
  consistent.
- "Conchoidal" (shell-like, curved ripples) breaks are a property of glassy rock (obsidian, flint); a planet-scale
  break in real rock would be rough and stepped. A low-frequency bulge plus mid-frequency ridged noise on the plane
  offset is a plausible stand-in; no source found that models planet-scale fracture surfaces for games.

### Gaps
- No primary source found for "conchoidal fracture" shading/geometry techniques in games.
- Did not read the Müller 2013 paper body (only the abstract); its specifics (fracture pattern alignment, island
  detection after cutting) are not verified here.

## 2. Reusing the parent's terrain exactly in a fragment (same generator, local frame, sparse subset of the parent grid)

### Takeaway
No game source describes this for planets, but the general fracture literature and Teardown both keep a piece's
**original voxel/shape data and move it as a rigid body** rather than regenerating it. Applied here: a fragment can
be "the parent's chunks inside the cell, under a rigid transform", which is exact by construction and needs no
relief scaling.

### Cited Findings
- Teardown: objects are "represented and modeled as voxel volumes on a regular grid", which "simplifies a lot of
  things both in physics and graphics when breaking them up" —
  [80.lv: Teardown developer breaks down multiplayer and voxel destruction tech](https://80.lv/articles/teardown-developer-breaks-down-multiplayer-and-voxel-destruction-tech)
- Teardown voxel shapes are dense, uncompressed 3D grids —
  [Voxagon blog: Year summary (2024-12-29)](https://blog.voxagon.se/2024/12/29/year-summary.html) (as summarised by search; the specific sentence was not re-read in the fetch)
- Teardown multiplayer: breakage is replicated as a stream of deterministic commands ("cut hole in this shape at voxel
  coord x,y,z", "reconnect joint to this shape"); "object hierarchies may separate, new objects can be created" —
  [Voxagon blog: The unlikely story of Teardown Multiplayer (2026-03-13)](https://blog.voxagon.se/2026/03/13/teardown-multiplayer.html)
- In the legalian octree continuity algorithm, a floating piece found by the search is moved into **a new octree with
  its own coordinate system** (the A* closed list is exactly the cells to move) —
  [Voxel continuity algorithm (2018)](https://legalian.github.io/voxel/2018/03/19/voxel-continuity-algorithm.html)

### Inferences
- Option A (current plan: new sphere, outer hemisphere remaps the parent patch with scaled relief) changes the
  shape of the land the player knew, needs a new grid per fragment, and two mapping functions (outer remap, inner
  break face). It is a special case that does not reuse the cut predicate.
- Option B ("sparse parent subset"): a fragment = {cell planes, rigid transform T(t), the parent's seed/bake and
  edit store}. A block query at fragment-local p maps to parent space q = T^-1 p and returns
  `parent_block(q) if in_cell(q) else air`; the parent answers `parent_block(q) if !in_cell(q) else air`.
  Same generator, same baked map, same edits, same grid indices (no new n, nothing invalidated). Chunks of the
  parent grid that intersect the cell become the fragment's chunk set (sparse); chunks fully inside the cell
  leave the parent. Meshing reuses the parent's mesher with the predicate applied; rendering draws those chunks
  with the fragment's model matrix.
  - Cost: one extra transform + k plane tests per block query during generation; meshes of chunks wholly inside
    or outside the cell are unchanged (only chunks the cell boundary crosses must be remeshed). Cheaper than
    baking a new sphere.
  - Edits: an edit on a fragment writes into the parent's edit store at q (keyed by the parent grid), or into a
    per-body store keyed the same way; saves stay one format.
- Gravity: after the break, "down" on a fragment should point at the fragment's own centre of mass, which is
  generally not the parent's centre. With Option B the fragment's land keeps its original orientation, so near the
  outer surface "down" will tilt toward the fragment's COM: the old surface becomes a slope that steepens toward
  the fragment's rim. This is physically right (a real shard does this) and matches the project's "real
  astrophysics" rule; whether it plays well is a taste call. A small fragment (few hundred m) has very weak gravity
  anyway. Option A hides this by inventing a new sphere whose surface is level, at the cost of not being the same land.
- Self-gravity rest shape: real bodies above roughly a few hundred km radius relax to spheres; a ~km-scale shard
  stays irregular (rubble-pile/monolith asteroids). So an irregular fragment is the realistic outcome for a 4 km
  planet's pieces. (General astrophysics knowledge; no source fetched — see Gaps.)
- Cube-sphere grid caveat: the parent grid's "vertical" columns are radial from the parent centre. In a fragment
  they are no longer radial to its own centre; blocks stay axis-aligned to the old grid, so a fragment's "up" is
  not aligned to its blocks except near where its local up matches the old radial. Building on a fragment then
  happens on tilted blocks. Acceptable for a broken piece, but it means Option B fragments cannot be "made into a
  proper little planet" later without a re-grid.

### Gaps
- No game found that does Option B at planet scale; it is an extrapolation from rigid-body voxel destruction.
- No source on how No Man's Sky, Space Engineers or Astroneer would handle a body splitting (none of them
  split planets, as far as found).
- No source fetched on the rubble-pile/hydrostatic-equilibrium size threshold.

## 3. How games handle destructible or fragmented planets

### Takeaway
None of the named games found does true runtime splitting of a voxel planet into new orbiting bodies. Outer Wilds
uses a hand-built modular crust whose pieces fall when damaged (authored, not procedural fracture); Space
Engineers has fully destructible voxel planets but leaves disconnected voxels floating; Universe Sandbox splits
bodies into sampled fragments in a simulation that is not voxel terrain.

### Cited Findings
- **Outer Wilds, Brittle Hollow**: the geode crust is built almost entirely from a modular rock kit (seven size-based
  sets, ~8 variations each, 50+ pieces); when a chunk of crust takes enough damage it falls into the black hole at the
  core — [Mobius Digital blog: Brittle Hollow rocks](https://www.mobiusdigitalgames.com/blog/brittle-hollow-rocks).
  Meteors from Hollow's Lantern hit and break the crust —
  [Mobius Digital blog: The erupting volcanic moon](https://www.mobiusdigitalgames.com/blog/the-erupting-volcanic-moon).
  Fan wiki: the crust falls over the ~22 min loop and some areas never collapse —
  [Outer Wilds wiki: Brittle Hollow](https://outerwilds.fandom.com/wiki/Brittle_Hollow?oldid=4638).
  How the fall is implemented (prebuilt pieces vs runtime fracture) is **not stated by the developer**; that pieces
  are predefined authored chunks is my inference from the modular kit and the fixed immune areas (unverified).
- **Space Engineers**: planets are "fully destructible, volumetric and persistent" —
  [ModDB: Update 01.108 Planets](https://www.moddb.com/news/update-01108-planets). Disconnected voxel chunks float in
  the air; players have asked Keen to detect unsupported voxels and convert them to ore or delete small groups, and a
  commenter noted an octree search for orphans should be cheap — no confirmation it was implemented —
  [Keen feedback thread](https://support.keenswh.com/spaceengineers2/pc/comments/113981/vote/toggle);
  [Steam discussion](https://steamcommunity.com/app/244850/discussions/0/3051736373911640053).
  Large planet edits (spherical removals of ~700 m) caused slow loads and a growing voxel cache, closed Won't Fix —
  [Keen bug report: permanent performance issues from large voxel edits](https://support.keenswh.com/spaceengineers/pc/topic/permanent-performance-issues-caused-by-large-voxel-edits).
  The voxel API names IMyStorage / IMyOctreeLeafNode (octree storage) —
  [Space Engineers API docs (unofficial mirror)](https://fresc81.github.io/SpaceEngineers/namespace_sandbox_1_1_engine_1_1_voxels.html).
- **No Man's Sky**: GDC 2017 "Continuous World Generation in No Man's Sky" (Innes McKendrick) covers voxel-based
  generation, polygonization, texturing and population, generated continuously in real time —
  [GDC Vault](https://gdcvault.com/play/1024265/Continuous-World-Generation-in-No);
  [Game Developer summary](https://gamedeveloper.com/programming/video-how-continuous-world-generation-works-in-i-no-man-s-sky-i-).
  Specific polygonization algorithm (dual contouring vs marching cubes) not confirmed by any source found. NMS does
  not break planets.
- **Astroneer**: environments are procedurally generated in "a uniquely rendered voxel engine" that lets players reshape
  terrain — [IGF: Astroneer](https://igf.com/astroneer). That it uses marching cubes is only a forum recollection,
  **unverified** — [Unreal forums](https://forums.unrealengine.com/t/how-to-make-this-voxels/77249). No planet splitting.
- **Universe Sandbox**: fragment size now depends on the volume of material ejected at collision start and a cap on
  total fragments (developer statement quoted on Steam, 2022) —
  [Steam discussion](https://steamcommunity.com/app/230290/discussions/0/5069383987781932778). Community wiki: bodies
  above 100 km radius get 100 "sample fragments" for Roche fragmentation (unofficial, possibly outdated) —
  [Universe Sandbox wiki: Roche Fragmentation](https://universesandbox.gamepedia.com/Roche_Fragmentation).
  Per-object data (temperature, mass, composition) drives hand-written shaders —
  [Universe Sandbox blog: science](https://universesandbox.com/blog/category/science); simulation being rebuilt on
  Unity DOTS for more objects/fragments — [Universe Sandbox roadmap 2024](https://universesandbox.com/blog).
  SPH for collisions was described as planned in an older devlog — [Universe Sandbox: SPH devlog](https://universesandbox.com/blog/?p=3960).
- **Teardown**: loose voxels become new rigid-body objects (third-party descriptions, e.g.
  [Unity discussions](https://discussions.unity.com/t/want-to-recreate-teardown-destructable-voxel-physics/828648));
  at review time the game did not model structural stability, so buildings could stand on one voxel —
  [PC Gamer review](https://pcgamer.com/teardown-review); a structural-integrity prototype was later shown —
  [80.lv](https://80.lv/articles/this-real-time-voxel-building-demolition-is-so-satisfying/).
- **7 Days to Die**: block stability is recalculated when a block changes (event-driven, per player testing); a
  vertically supported block to bedrock never collapses; community-cited formula SI = floor(MaxLoad / Mass) —
  all community sources, unverified —
  [7d2d wiki: drop mining physics](https://wiki.7d2d.net/hosting/community/drop-mining-physics/);
  [gamever.io knowledge base](https://gamever.io/knowledge-base/how-structural-integrity-works-in-7-days-to-die).

### Inferences
- There is no proven "elegant known method" in shipped games for splitting a voxel planet; the field's proven
  pieces are (a) Voronoi/half-space cells for the cut and (b) "disconnected voxels keep their data and become a new
  rigid body" (Teardown, octree continuity). Combining them is the natural design; the hemisphere remap is not
  something any found game does.
- Outer Wilds shows that a curated, authored break (fixed pieces, fixed immune zones) reads well to players;
  deterministic seeds + fixed cell layout per seed give the same effect procedurally.

### Gaps
- No usable sources found for Kerbal Space Program, Dual Universe, Planet Crafter or Avorion destruction/fragment
  representation (not searched in depth: budget). Avorion's asteroids and ships are block-based and break apart, but
  I found no source for the mechanism; treat any claim about them as unverified.
- No developer talk found on Brittle Hollow's fall implementation.
- Minecraft physics mods not researched.

## 4. Detached-island detection: one mechanism for a cave-in boulder and a planet fragment?

### Takeaway
Yes in principle: connected-components after an edit, then "move the island's cells into a new body with its own
transform", is the general mechanism in Teardown-style engines and in published voxel continuity work. At planet
scale a flood fill over every block is impossible, so it must work hierarchically (chunk/octree level bitmasks) or
be given the island explicitly (the cut cell) and only verified locally.

### Cited Findings
- Gustafsson's split check: each shape gets an ID, touching shapes merge IDs ("classic graph theory"), shapes sharing
  an ID form one rigid body; touch is a GJK overlap test —
  [Voxagon: Cracking destruction](https://blog.voxagon.se/2014/05/13/cracking-destruction.html)
- Octree continuity algorithm: each branch stores a bitmask of solid mass and whether it connects to neighbours in each
  direction; most edits resolve "with a handful of bitwise operations"; ambiguous subtrees go to a registry resolved by
  symmetric A* at that depth; a found floating piece is split into a new octree/coordinate system; unloaded chunks
  pause the search until loaded. It explicitly rejects pathfinding from one point to every voxel as too slow —
  [legalian: Voxel continuity algorithm](https://legalian.github.io/voxel/2018/03/19/voxel-continuity-algorithm.html)
- WSCG 2016 paper: islands detection for voxel (SVO) fracture, tunable to a level-of-detail accuracy; separated
  pieces are individual SVOs simulated as rigid bodies —
  [Domaradzki, WSCG 2016 (PDF)](https://dspace5old.zcu.cz/bitstream/11025/29529/1/Domaradzki.pdf)
- Common community recipe: after voxel data changes, check whether the piece is still one piece; if not, create a
  physics object from the separated part —
  [Unity discussions](https://discussions.unity.com/t/want-to-recreate-teardown-destructable-voxel-physics/828648)
- Teardown multiplayer replicates splitting as deterministic commands (cut, reconnect), not voxel data —
  [Voxagon: Teardown multiplayer](https://blog.voxagon.se/2026/03/13/teardown-multiplayer.html)

### Inferences
- Unification design: a `Body` = {transform, grid reference (parent grid + region predicate), edit store}. Two ways
  to create one: (1) **local edit → island found** (cave-in boulder: small flood fill bounded by a block budget, e.g.
  "if the fill from the removed block's neighbours reaches N blocks or a chunk known-anchored, it is attached");
  (2) **cut cell given** (planet break: the island is defined by the cell predicate; no search needed, only bookkeeping
  of which chunks move). Both end in the same "new body from region of parent grid" call. That is one mechanism with
  two front-ends, and it avoids any planet-scale flood fill.
- A bounded flood fill (stop at budget, treat as attached) is cheap and safe for gameplay boulders; the octree-bitmask
  method is the upgrade if large structures must be detected. Server-side, deterministic, replicated as a command
  (Teardown's model fits the project's server-authoritative delta protocol).
- Small islands (< some size) could become items/falling-block entities instead of bodies (the Space Engineers
  request), keeping body count low.

### Gaps
- No measured costs found for connectivity checks at planet scale.
- The WSCG paper was not read beyond the search snippet.

## 5. Rendering/meshing implications: SDF smooth meshing vs blocky voxels; cost of re-evaluating the generator

### Takeaway
Blocky meshing of a predicate-clipped grid needs no SDF meshing at all; the cut is just another reason a block is
air. Smooth SDF surfaces (marching cubes, dual contouring) are what NMS/Astroneer-style terrain uses, but they would
be a separate renderer path and are not needed for a 1 m block game.

### Cited Findings
- Dual marching cubes preserves sharp features compared to plain marching cubes (EasyVoxels plugin author) —
  [Unreal forums: Easy Voxels: Marching Cubes](https://forums.unrealengine.com/t/easy-voxels-marching-cubes/132008)
- Voxel Farm started on marching cubes and moved to dual contouring (third-party forum note) —
  [ModDB: Zee Voxel Engine](https://www.moddb.com/games/proven-lands/news/another-week-another-dev-update-zee-voxel-engine-marching-cubes)
- Runtime-deformed terrain in Unreal hits the problem that collision must be "cooked" before runtime —
  [Unreal forums](https://forums.unrealengine.com/t/can-i-modify-terrain-on-a-large-scale-without-using-voxels/297989)
- Space Engineers' large voxel edits grew the voxel-map cache and slowed loads (Won't Fix) — edits stored as diffs
  scale with edited volume —
  [Keen bug report](https://support.keenswh.com/spaceengineers/pc/topic/permanent-performance-issues-caused-by-large-voxel-edits)

### Inferences
- Storing the break as a **rule (cell planes + noise seed + transform)** rather than as voxel edits avoids the Space
  Engineers trap: a planet-scale cut written as edits would be millions of changed blocks; as a predicate it is a few
  hundred bytes in the save and on the wire.
- CPU cost of the predicate approach: only chunks the cell boundary crosses need a remesh; per block it adds k plane
  dot products + one noise sample (only for blocks near the cut, can be skipped when |plane distance| > noise
  amplitude). Chunks wholly inside the cell are moved as-is (render with new model matrix), wholly outside are
  untouched. The hemisphere-remap plan by contrast must generate every fragment chunk from scratch through a new
  mapping, and its baked maps and LOD would be a second set.
- LOD/far rendering: a fragment's far mesh can reuse the parent's LOD tiles clipped by the same cell, again with the
  fragment's transform; a remapped new sphere needs its own LOD bake.
- Collision/physics: the fragment is a rigid body made of the parent's chunks; collision queries transform into the
  parent grid frame and reuse the block collision code.

### Gaps
- No source found on the actual polygonizer of No Man's Sky or Astroneer (talk paywalled / no developer write-up).
- No benchmark sources for per-chunk generator re-evaluation cost; would need a measurement in this engine.
