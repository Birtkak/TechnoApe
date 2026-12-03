# How TechnoApe renders distant things today (local repo research, 2026-11-30)

Source convention: all sources are repository files (paths relative to the repo root); there are no URLs. "ADR NNNN" resolves via `docs/decisions/INDEX.md`. Nothing was run; every number is quoted from the file named. Where docs and code disagree it is flagged.

## 1. What is drawn near, mid and far: chunks, mesh format, meshing, LOD levels, selection, seams, view distance

### Takeaway
There is ONE terrain path for every distance: a per-body chunk octree/quadtree of 32^3-cell chunks (cells 1 m at level 0, doubling per level), meshed into 8-byte quads by a binary mesher on worker threads, drawn from one big quad buffer with multi-draw-indirect. Far terrain is the same mesher run on coarser, down-sampled cells ("blocky LOD"); seams are closed by skirts (border walls), not by transition cells. View distance is a multiple `k` ("Detail distance" setting, default 4, developer plays at 8) of each level's chunk edge, so level 0 reaches about 128 m (k=4) or 256 m (k=8) and every coarser level doubles, out to the root chunks.

### Cited Findings
- **Chunk size / levels.** A `Key{body,face,level,pos}` chunk "level L has cells of 2^L columns and layers, 32 cells per edge"; `span = CS << level`, `edge = BLOCK * span`; `CS = 32`, padded edge `P = 34` — `crates/engine/src/world/mod.rs` lines ~59-60, 837-870. So level 0 = 32 m edge, level 1 = 64 m ... doubling.
- **Root level / count of levels.** `root_level = (n / CS).trailing_zeros()` (`world/body.rs:23`); roots tile a face in at most 63 roots (`grid-and-planets.md` ~line 150). The 4 km planet (N=6144, 192 chunks per face edge) therefore has root_level 6 (my inference: 192 = 64*3). The older research note says "8 levels (cells 0.5 m to 64 m)"; that is from the flat-grid spike and is out of date (1 m blocks since ADR 0033) — `docs/research/voxel-rendering.md` "Far planet / LOD". `World::far` summary needs "about 12 levels on the 4 km planet" per `streaming-and-meshing.md` "Builds seen from afar" (the numbers do not agree with root_level 6 as I computed it; not resolved).
- **How a level is chosen.** `Streamer::splits`: chunk splits when `(distance to chunk bounding sphere - radius) < k * edge`, only for level > 0 — `crates/engine/src/stream.rs:620-623`. `Opts.k` = "A chunk splits when the camera is nearer than k chunk edges" (`stream.rs:39`). Setting `detail`: "Detail distance", steps `[3,4,5,6,8]`, default 4.0 — `crates/client/src/settings.rs:71`. Developer's own settings are detail 8 (`docs/decisions/archive/0111-optimisation-batch-1440p.md` line 22: "the settings file now says detail 8"). Derived: level-0 region radius ~ k*32 m = 128 m (k=4) / 256 m (k=8), level-1 chunks (64 m edge) out to 256/512 m, and so on up to the root chunks. A look-ahead walk from the position `prefetch` seconds ahead splits 10 % earlier (`stream.rs:739`).
- **Fundamental horizon scale.** Horizon at eye height 117 m (4 km planet), 165 m (8 km), 24 m (Luna) — `docs/design/fundamentals.md` table (section 0). So even detail-4 level-0 chunks reach past the true horizon on the small planets; farther levels exist mostly to show the curved planet and mountains.
- **Mesher.** "Binary greedy mesher: occupancy bitmasks per column, faces culled 34 cells at a time with shifts, then a greedy merge per slice over 32-bit rows (same material only)" — `crates/engine/src/mesh.rs:1-2`. Greedy is NOT dropped: the early note "greedy merging is off" (`docs/research/voxel-rendering.md` header) was replaced by "merging inside a lattice with interpolated corners (0025 I2)" — `grid-and-planets.md` line 229 and `process-gate-and-performance.md` ~line 181-183: `mesh` merges inside a lattice of `Body::lattice(level)` cells (8, halved while the sag off the sphere would pass half a pixel), `place()` interpolates vertices between exact lattice points; `greedy=0` draws every face.
- **Vertex/quad format.** Quad = 8 bytes: lo = x6 y6 z6 (w-1)5 (h-1)5 dir3; hi = block id low 8 bits | ao8<<8 | id high 4 bits<<16 | joins<<24 / cut bits — `mesh.rs:1-6`. Vertex pulling from a storage buffer; since ADR 0103 the terrain is drawn as indexed quads (`QUAD_INDEX`, four corners a quad, base_vertex = quad*4) — `crates/client/src/frame.rs:~24-30`. Quads grouped by face direction, then cutout, glass, still-model, water ranges (`Mesh` struct, `mesh.rs:12-30`).
- **Padded generation, no neighbour waits.** Chunk jobs generate a 34^3 padded grid themselves from the map/noise + edits — `voxel-rendering.md` "Faces across chunk borders"; `generate_raw` / `skirt` in `world/generate.rs`.
- **Coarse cell content.** Coarse cells sample the block at the cell centre (`voxel-rendering.md` "Far planet / LOD"); builds/edits are summarised per level (`World::far`, ADR 0109, `streaming-and-meshing.md` "Builds seen from afar": middle edit wins; else most common block once >= s counting blocks; one-wide tower drawn one cell wide).
- **Cover while loading.** A coarse chunk covers its children until they are all meshed (`Streamer::complete`, `kids_below`, `emit_below`, ADR 0038 B); a child wholly out of view no longer holds its parent (ADR 0073); `coarse_slow_s` gauge fails a benchmark run over 1 s — `streaming-and-meshing.md` "The LOD walk and the cover". ADR 0038 explicitly rejected "a whole-planet low-detail mesh kept drawn under everything" (draw path, z-fighting, VRAM) — `docs/decisions/archive/0038-seamless-world-switch-and-streaming-cover.md` options 2.
- **Seams between levels: skirts.** `SKIRT = 2` (`world/mod.rs:281`); `skirt()` in `world/generate.rs:153-168`: padding cells within 2 cells under air are turned to air, so each chunk draws its own border walls 2 cells deep; "a coarser neighbour's different surface shows as a step, never a hole" — `docs/benchmarks.md` lines 241-244 ("about 15% more quads at the worst view"). Planet-face seams: the grid folds over a cube seam (`fold`/`unfold`), plants read neighbour faces (ADR 0100). DOC/CODE DISAGREEMENT: `voxel-rendering.md` says "Not done: skirts or transition cells between levels" and "No LOD seam handling" — stale; skirts exist (benchmarks.md 2026-11-10 entry, code).
- **Cutout/leaf modes by level.** `Cut::Solid` for coarse levels (cutout blocks are one colour), `Shell`/`Full` on level 0 only; far levels draw glass in one colour at alpha 0.45 — `streaming-and-meshing.md` "The mesher's rules".
- **Far forest and canopy.** Levels 1-2: trees at the coarse column's middle (level 1) or four quarter points (level 2+) raise the column to the canopy; from level 3 (`heights::FLAT_CANOPY`, 8 m cells) the leaves replace the column's top block (the ground stays) — ADR 0100, ADR 0305 (2026-11-30). Costs of far tiles over forest: 0.77 / 1.4 / 1.9 / 4.4 ms per tile for levels 1-4 after ADR 0102 — `docs/perf-debt.md` row "Forest in the far chunks".
- **Rivers/water in far chunks.** Level 0-1 show every river; level 2 rivers from 4 m wide, level 3 from 8 m — `bake-and-landforms.md` ~468. Sea: flat water quads (`sea_quads`), "water writes no depth", the sea behind the horizon is not drawn from out of water — `sky-weather-and-water.md` ~838. Far stored water: coarse 4x4-column copy every 5 s past 256 m, flat 4 m tops (ADR 0250).
- **Height source for far levels.** Chunks of level L read bake mip L-3, "so a mip cell is about as wide as their columns"; levels 0-3 read mip 0 (+ roughness detail) on the 4/8 km planets — `bake-and-landforms.md` lines ~347, 552.
- **Texture at distance.** Past 150 m the painting fades to its mean colour (`blur = smoothstep(150,300,d)`, `shader.wgsl:526-528`); coarse blocks carry a `mean` colour (`gpu.rs:~1093`). Far grass takes the "meadow ground" painting where plants thin out (`shader.wgsl:~520`).

### Inferences
- No geomorphing, no transition cells, no impostor/billboard layer, no separate heightmap clipmap exists; the LOD is "re-mesh coarser voxel cells + skirts". A report writer weighing clipmaps/Transvoxel/CDLOD should see that the existing system is already a quadtree-per-face LOD with 2-cell skirts and a camera-distance split rule (CDLOD-like in selection, blocky in content).
- Level transitions pop (a chunk is replaced by its children when they are meshed); there is no cross-fade. The docs name the canopy step "10-20 m where a level 2 chunk's raised canopy meets a level 3 chunk's flat one" as unseen so far (ADR 0305 Open).
- Skirts hide cracks at +15 % quads (measured 2026-11-10 on the then-small planets).

### Gaps
- No exact default view distance in metres is stated anywhere I found; it follows from k and the level edges (derived above). The topmost drawn level at each planet size was not found stated.
- The ADR 0109 "about 12 levels" versus root_level 6 conflict was not resolved.

## 2. The planet from far away, from orbit, from Luna; seamless climb; depth precision

### Takeaway
There is no impostor, no baked low-res sphere and no whole-planet shell. From orbit the planet is the same chunk octree at its coarse levels (the roots are huge chunks); Luna is just another body streamed through the same path (while at least 1 pixel across); far bodies beyond that are point lights, a gas giant is analytic in the sky shader. Precision is solved by f64 CPU positions + camera-relative f32 on the GPU + reversed-Z infinite projection with Depth32Float.

### Cited Findings
- **Reversed-Z infinite.** `perspective_infinite_reverse(fov, aspect, 0.1)` — near plane 0.1 m, no far plane (`crates/client/src/frame.rs:928`); frustum planes: "reversed-z infinite: ... no far plane" (`frame.rs:6`); `Depth32Float` and `depth_compare Greater` (`gpu.rs:35, 1458-1460`).
- **Camera-relative / f64.** "Positions are f64 on the CPU and camera-relative f32 on the GPU, so there is no precision loss at the moon (a floating origin without moving the world)" — `voxel-rendering.md` "Far planet / LOD". World positions are `DVec3` (e.g. `World::frame_at`, `stream.rs` imports `DVec3`); the TLAS "is rebuilt in the camera's frame" (`rendering-and-lighting.md` "Acceleration structures").
- **Planet seen from orbit = coarse chunks.** `Streamer` roots are per body, face, band (`stream.rs:509-525`); a bug report from 10.6 km up ("lods are still ugly", 2026-11-29_15-19-14 `bugs/.../report.md`) concerns far canopy rendering, confirming chunks are what is seen. ADR 0305: "from orbit a forest was a field of lone cubes with dark sides"; still open: "the colour speckle left ... and the grassland's flat saturated green from orbit".
- **Orbit benchmark runs `run=orbit`**: "from the ground straight up, across to Luna, land, back, with no load screen" — `docs/plans/roadmap.md` ~187. Orbit draws far fewer draws/quads than stand (see section 7).
- **Hard band seen from space.** ADR 0038 C (report 2026-11-11_13-06-37): terrain lighting for "terrain past the streamed range" used the planet's own sphere for its horizon; "from orbit or the moon it is a hard edge" — `archive/0038-...md` section C; `rendering-and-lighting.md` "Direct sun ... what the own body's sphere leaves (its horizon, for terrain past the streamed range)". Resolution of C not re-read by me.
- **Other bodies.** A body streams only while >= 1 pixel across (`stream::IN_PX = 1.0`), drops under 0.5 (`OUT_PX`), or while the camera is in its frame; home and Luna stream wherever the camera is, "Luna is about 5 pixels across from Terra" (`bodies-and-orbits.md` "Sixteen bodies, loaded on approach", ADR 0175). Dropping Terra's 18,000 chunks at once lost the GPU device (BLAS freed under a frame still tracing) — same section.
- **Point-of-light stage.** Far bodies are points (`sky::point_light`), handed over to the disc/mesh between 1.5 and 4 pixels (`HAND_LO`); a lazy body holds the point until the ground is "ready" so "no frame shows neither point nor ground" (ADR 0174/0175, `bodies-and-orbits.md`).
- **Gas giant** drawn analytically in `fs_sky` (`shader_sky_fx.wgsl` `giant`), nothing streamed (ADR 0174).
- **Stars/sun/moon.** Stars fixed in the inertial frame, turn with the planet's spin; star band and a layer of bright stars in `stars()` in `shader.wgsl`; the sun is a real sphere 4.6 km radius at the origin, 0.53 degrees, drawn by the sky pass with limb darkening; the moon is terrain (a mesh body) so eclipses need no special case — `rendering-and-lighting.md` "The sky as the renderer sees it".
- **The map as a globe UI** (map zooms out to system, globes with relief, ADR 0201) is a separate UI renderer in `crates/client/src/globe.rs`, not the world view.
- **Pillar.** "Mining scars show from orbit, so far LOD must draw edits and buildings, not just generated terrain" — `docs/design/fundamentals.md` line 70; delivered by ADR 0109.

### Inferences
- The "seamless climb" costs nothing special: the chunk selection walks the same octree, the frame changes with SOI hysteresis (ADR 0022, `rendering-and-lighting.md`), and the camera-relative f32 + infinite reversed-Z removes precision handling. The price is the volume of coarse chunks (see section 7: orbit run has 1.3 GB VRAM alloc).
- Because ray-traced light needs a BLAS per chunk mesh and the horizon for terrain past the streamed range is an analytic sphere (see 6), an impostor sphere would need to supply that same analytic light term.

### Gaps
- Not found: any statement of the maximum altitude/level at which Terra's coarsest level is drawn, or how many levels are drawn from orbit. The resolution text of ADR 0038 C was only seen by title/heading.

## 3. The planet bake: what it stores, resolution, size; far-field data source?

### Takeaway
The bake is already a far-field data source: a per-cell (not per-column) heightmap and biome map with a mip chain, and the far chunks already read the mips. Resolution is 10 m cells on the 8 km planet, 8 m on 4 km. The map is about 19 MB on the 4 km planet; the client downloads it whole from the server.

### Cited Findings
- **Fields stored.** `bake::Map`: `h: Vec<f32>` (metres over the sea, lake bed under water), `biome: Vec<u8>`, `spawn`, `rivers: Vec<Reach>` (cell, drains-into, area/flow), `lakes: Vec<(u32,f32)>`, `climate: Option<Climate>` (air columns 128 m: ground and water share, the year's three means, air state), `rock: Vec<u8>` (rock province). Serde-skipped, built on load: `mips` (2x2 means), `rough` (metres of detail per cell), `lines` (river lines), `air` grid — `crates/engine/src/bake/mod.rs:98-138`. Layout: cell (f,i,j) at index (f*m + j)*m + i; `m` cells per face edge.
- **Resolution.** "per 8 m cell the height over the sea and the biome" (`bake-and-landforms.md` "The bake in the engine"); planets of N >= 12288 (8 km) bake on **10 m cells** with 24 fine erosion steps (ADR 0293, map version 17; 12 m cells in ADR 0292 were too coarse for the developer); 4 km planet = 8 columns a cell ("On the 4 km and 8 km planets (8 columns a cell) levels 0 to 3 read mip 0 and get the detail", `bake-and-landforms.md` ~552 — slightly out of date for 8 km after ADR 0293).
- **Heights per column.** Catmull-Rom spline through 4x4 cells folded over seams, plus roughness detail by slope (ADR 0058). `AMP` 400 m, ground clamp 378 m on map versions 6-7 (`bake-and-landforms.md` ~346-349).
- **Size.** 4 km planet map about 19.2 MB (17.7 MB earlier; `benchmarks.md` 2026-11-11 and 2026-11-12). `Map::rough` adds 3.5 M cells / 14 MB on the 4 km planet (~56 MB on 8 km) in RAM (`bake-and-landforms.md` ~546). Files on disk in `saves/bakes/` (listing 2026-11-30): `seed-1337-planet-1664-v102.map` 20.8 MB (Luna-type), `seed-112698200-planet-3328-v102.map` 83.1 MB, Mars-like 84 MB, others 70.8 MB / 17.7 MB / 0.28 MB. No 8 km Terra file was in that listing (I did not search other folders).
- **Time.** 8 km (12288) bake 172 s (after the 2026-11-28 speedup; 36-40 s for 4 km), 76.5 s with 10 m cells and 24 steps (ADR 0292/0293, `play` build). Bake-ahead of a seed is once, kept on disk by hash (`saves/bakes/`).
- **Download.** `ToClient::Map` pieces of 1 MiB; 18 MB for the 4 km planet; server makes pieces once — `bake-and-landforms.md` "The download"; `net.rs:139`.
- **Far use today.** Far chunks read mips and the biome's mean colour (levels' ground colours are "tinted blocks so far chunks show each biome's colour with no renderer change", ADR 0043).
- **Not stored per column in the bake:** plants, caves, ores, blocks: these are generated on demand per chunk (`generate_raw`, `plants_with`, `tile_ores`). Minerals/caves/rock detail are therefore NOT available for a far-field without running the generator.
- **Determinism.** Deterministic on one machine, not bit-equal across machines (`grid-and-planets.md` ~166-167); `bake_same_as_kept` test (`benchmarks.md` 2026-11-28).

### Inferences
- A far impostor/clipmap source could reuse `Map.h` + mips + `biome` directly: it is exactly "height + colour class per 8-10 m cell", already on the client in RAM, no extra network. Edits are not in it (they live in `World::far`).
- A 10 m cell is coarser than the 1 m block; at level-3+ chunks (8 m cells) the bake resolution matches the far cell, so the mips are enough for level >= 3.

### Gaps
- RAM footprint of the full 8 km Terra map plus mips plus rough: not found as a single number (the 56 MB `rough` for 8 km is quoted). Planet count: the roadmap says "4 km Terra as the default again"; the 8 km planet is the "every new world" default in ADR 0292, so default size may be changing.

## 4. Non-terrain things at distance

### Takeaway
Most small things are range-limited, not LOD'd: plants/clutter within about 48-112 m, fluff/cards near, models and creatures drawn as full painted-box models without LOD, particles local, lamp light 24-48 m. Distance atmosphere is a haze toward the horizon colour plus optional volumetric fog (default off) and half-resolution ray-marched clouds. The shadow/light is traced, not mapped.

### Cited Findings
- **Plants.** `PLANTS_FAR = [48, 80, 112]` m per Vegetation setting, "shrinks into the ground over the last fifth, so they thin and none pops" (`crates/client/src/frame.rs:~18-21`, ADR 0091); asserted under 120 m (ADR 0104). Past that the ground takes the meadow painting. Clutter default 1 per 4 columns on level-0 chunks only (`streaming-and-meshing.md`). Far plants from level 1+ are the "far canopy" in the ground (above).
- **Fluff cards on leaves.** Tried cutting past 40-64 m: "far crowns turn back to cubes at 1440p (a taste call, ADR 0103)" — `perf-debt.md` rows 0090/0099.
- **Models / creatures / players.** "Still models" (static) go in the chunk mesh (8-byte quads, face table); moving things are instanced painted-box models; "pieces ... an instance"; `MAX_MQUADS` 131,072; box quads "one a pixel" (`perf-debt.md` rows 0114, 0116, model quads row). No distance LOD found; "Other players' held light and shadows step at 1 Hz until players are drawn moving" (`rendering-and-lighting.md` Open). Animals near a player are sent by the server (`ToClient::Animals{seen,gone}` ADR 0083); the dev telescope row (ADR 0306) keeps "a watch point for live things".
- **Lamps / block light.** Lamp grid 32^3 cells of 4 m (older) — now `LAMP_R` 24 m, `LAMP_REACH` 48 m, up to 64 nearest lamps from edits, 8 m grid cells, 3 rays per pixel (`rendering-and-lighting.md` "Block light"; `gpu.rs:162`). Far lamp blocks draw emissive via `terrain_lit` but "its light on the ground is not drawn" (ADR 0109).
- **Shadows.** Ray-traced (hardware ray queries, `EXPERIMENTAL_RAY_QUERY` required, no fallback; ADR 0022, "Ray tracing off" ADR 0273 is a setting that drops all shadows). Terrain out of view still casts shadows via the streamer's hidden list. The parent chunk is a shadow caster where a hidden child is not meshed: "the shadow pops in when the child lands" (ADR 0073, accepted).
- **Water/sea/rivers.** Sea is flat water quads with its own pipeline (ADR 0071) and traced reflection/refraction; far water is not hazed into the air "as far ground is" (known shortcut ADR 0071); "The sea behind the horizon is not drawn when the camera is out of the water (water writes no depth)". Wind sea `Waves` sent within `WAVE_RANGE` 2048 m (`crates/server/src/lib.rs:135`).
- **Clouds.** Half-resolution march once per 2x2 pixels, composited by each pixel's own distance (ADR 0206); cloud base 250 m (ADR 0105); clouds end at the sea sphere (ADR 0098). Cost 1.0-1.4 ms of the screen stage at 2560x1440 (`perf-debt.md` ADR 0104 note).
- **Atmosphere / fog / aerial perspective.** Constant-colour distance haze: `haze` (frame.rs ~1250) = sky horizon colour; "far ground fades into it, a third of the way by 1 km" (`air/2500` factor, `frame.rs` comment ~1244-1247; `shader_sky_fx.wgsl:108`). Volumetric fog (ADR 0275): off/low/high, default **off**, marched at half resolution, 160 m / 8 steps or 320 m / 20 steps, mist scale height 30 m + haze 600 m scale height; only on body 0 so far; costs +0.9/+1.8 ms (stand) per `perf-debt.md`. No real atmospheric scattering model (Rayleigh/Mie LUT) was found; the sky colour is `sky_colour()` in `shader_sky_fx.wgsl:91` (not read in detail).
- **Night/eclipse far light.** Eclipses are real blockage (spheres); on bodies other than the camera's, "lit by white sunlight (`sun_on`)" — `rendering-and-lighting.md`.
- **Particles / effects.** Local (`fx_cap` pool); meteorite events sent to every client within 6 km (seen) / 3 km (heard) (ADR 0304).

### Inferences
- Because plants are range-clipped at 48-112 m and the far canopy is baked into coarse chunk columns, there is a mid-distance transition (about 100 m to level 1-2) where plants vanish and the ground gains the meadow painting; the designers hid it with shrink and ground-paint blending.
- No billboard/impostor system for trees exists.

### Gaps
- Draw distance for creatures/models/dropped items: not found (looked in `plants-and-creatures.md`, `effects-and-sound.md`).
- Whether clouds are drawn over far terrain with per-pixel depth (yes by ADR 0206's wording) versus sorted; the exact cloud range not found.

## 5. Rendering pipeline facts

### Takeaway
Hybrid: rasterised terrain with a thin G-buffer and traced lighting (hardware ray queries required, a BLAS per chunk and a TLAS rebuilt in the camera frame), CPU frustum + analytic horizon culling, one big quad buffer and multi-draw-indexed-indirect, sorted near to far, no occlusion culling, no MSAA/TAA (FXAA and spatial EASU/RCAS upscaling only).

### Cited Findings
- **Required GPU:** hardware ray queries (Vulkan, `EXPERIMENTAL_RAY_QUERY`), no fallback; client refuses to start — `rendering-and-lighting.md` "The developer's calls". Also required `RG11B10UFLOAT_RENDERABLE`; optional `INDIRECT_FIRST_INSTANCE`, `TIMESTAMP_QUERY(_INSIDE_ENCODERS)`, `PIPELINE_CACHE` — `crates/client/src/gpu.rs:1223-1245`. `max_buffer_size` taken from the adapter (`gpu.rs:1236`). wgpu 30.
- **Forward vs deferred.** Terrain pass writes a thin G-buffer, 16 bytes/pixel (direct light Rg11b10Ufloat, albedo Rgba8Unorm, normal+distance Rg32Uint) and the fragment shader traces the light itself (`terrain_lit`); then bounce `gi_trace` per 2x2 px, temporal + 3-4 a-trous, composite — `rendering-and-lighting.md`, `process-gate-and-performance.md` ~170-183 (ADR 0025 J2). So: rasterised forward-with-thin-G-buffer plus a screen-space composite, not a classic deferred.
- **Draw calls.** One quad buffer with a first-fit free list (`Alloc`, `stream.rs:51`), cap 32 M quads = 256 MB since ADR 0120 ("`QUAD_CAP_M`", `lib.rs:51`); `MAX_CHUNKS = 1<<16` per list (`gpu.rs:125`); indirect regions IND_LAND/CUT/GLASS/STILL/FLUFF; `multi_draw_indexed_indirect` (`frame.rs:1769`); indirect buffer rebuilt on the CPU every frame; wgpu indirect validation switched off by `InstanceFlags::empty()` (`voxel-rendering.md`). "Visible draws sorted near to far by `DrawChunk::dist`"; "A depth pre-pass for opaque terrain does not pay [0103, 0111]" (`process-gate-and-performance.md` ~174); later (2026-11-29) a depth prepass with light under `Equal` was added, `prepass=0` the old way (`perf-debt.md` ADR 0108 row: G-buffer 5.98 -> 5.04 ms on the 8 km view). Draw list is draws_avg ~80 in orbit, ~400-500 on the ground (`benchmarks.md`).
- **Culling.** CPU frustum on bounding spheres (`frame.rs:3-15` `frustum_planes`, `Streamer::hidden`), analytic horizon cull: chunk wholly in the shadow cone of the never-meshed core sphere (`stream.rs:490-492` `horizon_hidden`, `Opts.horizon`). Hi-Z occlusion "rejected for the benchmark, wanted later for caves" (`voxel-rendering.md` summary). Per-direction face ranges were removed (ADR 0003 note). A chunk wholly out of view is "hidden" but still cast-only for shadows.
- **GPU-driven?** No: selection, culling, indirect-buffer generation are CPU on the frame thread (`select` + `submit`); only BLAS expansion (`rt::expand`, 2^17 quads per frame, `rt.rs:17`) is GPU compute, plus the lighting/fog compute passes. The `select` walk at detail 8 on the frame thread is a known cost (see section 7).
- **AA / upscaling.** No MSAA (`sample_count: 1`, `gpu.rs:33,55,99,1322,1336`). Graphics settings: Anti-aliasing off or FXAA (default off), Sharpness; Render scale 50-100 % with spatial EASU+RCAS (ADR 0272, 0277). TAA/SMAA rejected for now; DLSS researched, not built (needs motion vectors and jitter the game lacks). — `rendering-and-lighting.md` ADR 0272/0277.
- **Frame pacing.** Present mode immediate, all uploads through `queue.write_buffer`, no blocking maps (`voxel-rendering.md` "Frame pacing"). Pipeline cache on disk (`cache/pipelines-<adapter>.bin`, 4.9 MB; compile without it about 113 s, ADR 0260).
- **Tracing scope.** "A surface traces only its own body's terrain; other bodies block light as analytic spheres"; TLAS instance mask 8 bits, four nearest bodies get lanes (ADR 0175); `TLAS_FIRST = 4096` instances; TLAS rebuilt when instances change (not camera moves) (`rt.rs` header).
- **Shader compile cost.** `fs_water` 65-70 s of 113 s at start; 4.9 MB cache (ADR 0260).

### Inferences
- Any new far-field layer must feed (or knowingly bypass) the same ray-traced light: BLAS per mesh and TLAS instances, 4 body lanes, 2^17 BLAS quads/frame budget and `MAX_CHUNKS` 65,536 are existing ceilings.
- GPU-driven culling + MDI-count would be new work; wgpu 30 supports `MULTI_DRAW_INDIRECT_COUNT` natively (`voxel-rendering.md`), but the code uses plain `multi_draw_indexed_indirect` with CPU-built args.

### Gaps
- Exact current default for the prepass and its flag name beyond "`prepass=0`" not confirmed in code (took from `perf-debt.md`).

## 6. Block edits to distant chunks and what the server sends about far terrain

### Takeaway
The server does NOT stream terrain. The client rebuilds the world from the seed/bake (downloading the whole baked map once) and applies `Edits` broadcast; far LOD of edits is computed on the client from its own edit summary (ADR 0109). The wire has no view radius for terrain; ranges apply to water, waves, animals, events.

### Cited Findings
- `Welcome{seed, bodies:(n, map hash), ...}` then `Map` pieces (1 MiB), then `Edits(Vec<(Block,u16)>)` "brings what changed"; the server "each tick broadcasts the changed blocks and the player list" — `crates/engine/src/net.rs:126-141`; `multiplayer-saves-and-data.md` lines 31-32, 56. I found no spatial filter on edits in the docs (broadcast); not verified in server code.
- **Far edits.** `World::far` (client-only, optional): per chunk of every level the cells' sums and an `Arc<FxMap<cell,block>>`; `set_block` updates one cell per level; ~1 us per edited cell, 236k edits load +0.2 s, some tens of MB; "The server keeps none" — ADR 0109 in `streaming-and-meshing.md`. Edits at levels 0-4 remesh the chunks that draw the cell (`stream.rs:1429`). A slot loaded but not drawn is not meshed for an edit (ADR 0109). Not done for builds in free space.
- **Water on the wire.** `Water` tiles within `WATER_RANGE` 256 m (nearest first, byte budget); `FarWater` coarse copies past that every 5 s (ADR 0250); `Waves` within 2048 m (`crates/server/src/lib.rs:123-135`).
- **Events.** Meteorite seen within 6 km, heard within 3 km (ADR 0304).
- **Piles.** "shortcut: every pile goes to every client; by region, as entities, when littered faces make the list long" (`net.rs:154-156`).
- **Save/edits at scale.** Snapshot copies every edit on the tick thread (tens of ms at a million edits every 30 s) — `multiplayer-saves-and-data.md:421`.

### Inferences
- Consequence for LOD design: far terrain is a pure function of (seed, bake, edits) on the client, so any far-field representation must be regenerated from the same inputs and edit summary; nothing needs to be streamed.

### Gaps
- Whether `Edits` broadcast is filtered by distance in `crates/server`: not found in docs; code not searched.

## 7. Measured costs

### Takeaway
Best current numbers: tests/perf/baseline.json (play build, quick runs) gives GPU p50 4.2 ms stand / 3.8 fly / 1.9 orbit and frame-thread work 0.7-2.4 ms; the old series show ~400-730 k quads on the ground and ~90-300 k in orbit. At the developer's 2560x1440, detail 8, GPU is the bound (forest 16.5 ms GPU), and in play the game ran at 12.2 ms p99 against the 8.3 ms budget (roadmap).

### Cited Findings
- **`tests/perf/baseline.json`** (current baseline, units: work_ms = frame-thread work, gpu_ms_p50, job_us_avg = mesh job average, gpu_alloc_mb): stand 1.285 / 4.248 / 982 / 738; fly 1.005 / 3.768 / 657 / 871; **orbit 0.713 / 1.935 / 1681 / 1315**; edit 2.44 / 6.285 / 887 / 1183; sim 2.309 / 7.822 / 846 / 1176 (tick p99 13.08); fx 1.721 / 4.368 / 726 / 738.
- **Old series with traced light** (`docs/benchmarks.md`, 1920x1080, 4 km planet, release, 2026-11-11 after ADR 0025): stand 566 fps, p99 2.46 ms, VRAM 811 MB, quads 401k, draws 402; fly p99 4.24 ms, 215k quads; orbit p99 3.18 ms, draws 80, **92k quads**, up to 214 missing chunks; edit p99 4.95. Meshing 930-950 chunks/s on the workers. Before the pass (traced-light first series): stand 589k quads, VRAM 1064 MB.
- **Orbit cost shape.** `orbit` is cheapest in draws and quads (80 draws, 92k-160k quads) but costs most in alloc (baseline 1315 MB) and mesh job time (1681 us average, because coarse far tiles generate expensive height/forest samples) — baseline.json vs rows above. Missing chunks in orbit "went up, at most 214 against 162 before; not looked into" (`benchmarks.md`). Orbit p99 8.1-8.6 ms (over 8.3), GPU p50 1.85 vs 1.59; "the 83.6 ms max and 21 missing chunks are streaming, not the renderer" (`perf-debt.md` row "Orbit's GPU", 2026-11-29).
- **Developer's settings (2560x1440, detail 8)**: forest stand GPU p50 16.5 ms (G-buffer 12.4) at detail 4 (ADR 0111); at detail 8 stand frame-thread work 8.3 -> 1.07 ms after not walking every frame; forest flight select p50 8.2 ms (16 M-quad buffer full, 3,874 chunks missing) -> 2.59 ms with 32 M-quad buffer (ADR 0120: +128 MB buffer always, +340 MB in that flight; `perf-debt.md` ADR 0105 row). `walk_cost`: a walk 534 -> 256 us at detail 4 and 1999 -> 860 us at detail 8 (ADR 0120). "A walk at detail 8 starts from some 25,000 roots" (`stream.rs:~346`).
- **Dev-PC play numbers.** Walk at 1440p: 82-120 fps (`perf-debt.md` rows for metal mirror, texel relief); fog at 1440p high: GPU 10.7 -> 8.3 ms p50 on the 8 km F9 view; "the game ran at 12.2 ms p99 against 8.3 in play" (`plans/roadmap.md:143`).
- **F9 view from 10.6 km** (bug 2026-11-29_15-19-14, F3 state): 180 fps, 5.56 ms average, worst 1 % 6.05 ms, GPU 3.16 ms, RAM 1328 MB, VRAM 2685 MB (`bugs/2026-11-29_15-19-14/report.md`).
- **Mesh job time.** Level-0 job around 330-1000 us/chunk (`baseline.json`, `perf-debt.md`); far forest tiles 0.77-4.4 ms levels 1-4 (ADR 0102). Binary mesher 50-300 us per chunk is the reference literature number (`voxel-rendering.md`, self-reported). Worker pool = rayon (cores - 2).
- **Costs of far-ish features** in `perf-debt.md`: far forest +0.28 ms GPU p50, quads 830k -> 987k, VRAM 1093 -> 1349 MB (ADR 0100); AMP 400 made `select` visit ~4,500 more air slots; the ceiling per region is still "left".
- **Budget** (ADR 0004, `CLAUDE.md` principle 9): p99 <= 8.3 ms, no frame > 16.7 ms, RAM <= 8 GB, VRAM <= 6 GB. Observed RAM peaks: 16 km planet quick stand 6.5 GB before ADR 0267 fix, 3.7 GB after (`grid-and-planets.md` ~143-155).

### Inferences
- LOD in this engine has so far optimised triangle/quad counts (orbit 92k quads is lean) but the pressure is elsewhere: the frame-thread `select` walk (CPU) at detail 8, the quad-buffer size (VRAM), and the G-buffer/traced-light cost per pixel at 1440p (GPU). A new far-field technique helps only if it cuts walk time, VRAM, or fragments that trace light.

### Gaps
- No single table of the current run numbers at the default planet size with the latest code; baseline.json holds only five metrics per run and no p99/quads/draws. Old series quad counts are pre-ADR 0100/0105 and pre-1 m worlds in part. The rest of `docs/perf-debt.md` (lines 62-222) was not read.

## 8. Known problems about distance named by the developer or docs

### Takeaway
The developer's complaints are about far look quality ("lods are still ugly"), seams/holes in fast flight and hard bands from orbit; the docs list pop-in, cracks (mitigated), forest speckle, and missing far lamp light as open.

### Cited Findings
- Bug 2026-11-29_15-19-14: "lods are still ugly" from 10.6 km over Terra (`bugs/2026-11-29_15-19-14/report.md`) -> ADR 0305 (leaves on own ground from 8 m cells); still **open**: "colour speckle left (leaf tops against bare ground, column by column, where the four points disagree)", "grassland's flat saturated green from orbit", "the 10-20 m step where a level 2 chunk's raised canopy meets a level 3 chunk's flat one" (`streaming-and-meshing.md` ADR 0305).
- Roadmap lane "World look: river walls, shore foam, the bucket's water, **far land**" in work 2026-11-30 (`plans/roadmap.md:126`).
- F9 2026-11-11 "flying quickly now make it so everything goes invisible" -> holes in fast flight -> cover logic (ADR 0038 B); creative flight up to 10 km/s (ADR 0073); test of 6 s at 1000 m/s; "A hard band across Terra seen from far away" (ADR 0038 C, report 2026-11-11_13-06-37).
- Cracks: "Blocky levels differ by whole cells, so a crack can show at a level border; the filmstrips are the check" (`voxel-rendering.md`), skirts since 2026-11-10; "a pop on cliffs is possible and unfilmed" (ADR 0058 line 62). Fundamentals promises a crack detector and pop detector (`fundamentals.md` lines 173-176).
- Accepted shadow pop: "ray-traced shadows lose the parent as a caster where a hidden child is not meshed yet; the shadow pops in when the child lands" (ADR 0073).
- Far lamp light on the ground is not drawn (ADR 0109); a one-wide far tower stays as wide as a cell.
- Missing chunks in orbit and flight (`benchmarks.md`), quad buffer full at detail 8 (ADR 0111, resolved by 32 M cap ADR 0120).
- Water seams: "a cube edge has a seam in the water mesh"; far water not hazed (`sky-weather-and-water.md` ~848-850).
- No temporal AA/TAA, so shimmer is handled by distance texture fade (150-300 m mean colour) only; the star drift when flying is "left physical" (ADR 0072).
- Roadmap order 2026-11-30: bug lanes, machines/shaft, Steam Age, finding ore, **an optimisation batch** down `perf-debt.md`, Electric age, **Space: jetpack and the climb to orbit, then Luna** (`plans/roadmap.md` 134-145). So orbit/Luna flight play is scheduled last; LOD work is not a named roadmap item beyond "far land" and the optimisation batch.
- Vision: "Far terrain is honestly coarser" (`docs/design/vision.md:35`); "Mining scars show from orbit, so far LOD must draw edits and buildings" (`fundamentals.md:70`).
- Open performance ideas named for distance work: "the ceiling per region (the highest the ground, plants, water and edits reach under a node) so the walk never makes slots in the air" and "the walk on a worker" (`perf-debt.md` ADR 0105/0120 row); Hi-Z occlusion wanted for caves later; mesh shaders and ray marching/SVDAG rejected (`voxel-rendering.md`).

### Inferences
- The developer cares most about the far LOD LOOK (colour, shape continuity, forest from orbit) and zero visible holes; budget cost matters less until the optimisation batch ("Features first, speed in batches", CLAUDE.md principle 14).
- A technique requiring skirt-free seam stitching, geomorphing or cross-fades would be a look improvement, not a performance fix, and would conflict with the "no new ADR/engine area writer" process only mildly (one session per area, principle 15).

### Gaps
- I did not read the 2026-11-30 bug reports other than 15-19-14 (the `bugs/2026-11-30_*` folders were listed, not opened) so a newer far-land complaint may exist. `bugs/plan-2026-11-30.md` exists and was not read.

## Sources checked (files read, in whole or part)
`docs/research/voxel-rendering.md`; `docs/decisions/INDEX.md` (grep), `streaming-and-meshing.md`, `rendering-and-lighting.md` (lines 1-125, 330-451), `bodies-and-orbits.md` (195-260), `bake-and-landforms.md` (47-70, 339-397, 821-840), `grid-and-planets.md` (grep), `multiplayer-saves-and-data.md` (grep), `sky-weather-and-water.md` (grep), `process-gate-and-performance.md` (170-192), ADRs `archive/0038*`, `0111*` (partial); `docs/benchmarks.md`; `docs/perf-debt.md` lines 1-61; `tests/perf/baseline.json`; `docs/design/fundamentals.md` (8-20, 70); `docs/plans/roadmap.md` (grep + 118-150); `bugs/2026-11-29_15-19-14/report.md`; code: `crates/engine/src/stream.rs` (1-125, 500-530, 610-624), `mesh.rs` (1-66, 100-114), `world/mod.rs` (825-870), `world/generate.rs` (152-168), `world/heights.rs` (225-243), `bake/mod.rs` (1-60, 98-138), `net.rs` (126-190); `crates/client/src/frame.rs` (1-40, 1240-1262, grep), `gpu.rs` (grep), `rt.rs` (grep), `settings.rs:71`, `shader.wgsl` (520-532), `lib.rs:51`; `crates/server/src/lib.rs` (grep).
