# Distant terrain rendering in block/voxel games (state as of late 2026)

Scope note: research was capped at about 15 tool calls. Several primary sources returned HTTP 429/404 or contained no internals (Voxy README/DeepWiki, DH README). Only sourced facts are in "Cited Findings"; anything not sourced is in Gaps. Treat this note as partial: strong on Aokana (the one paper with numbers on a 5600X-class machine), binary greedy meshing, godot_voxel, and Minecraft-mod ecosystem facts; thin on Voxy/DH internals, Veloren, Vintage Story, Hytale, hobby engines.

## Minecraft LOD mods (Distant Horizons, Voxy, Nvidium, Bobby, newcomers)

### Takeaway
DH is a CPU-meshing LOD mod with a SQLite store and optional server-to-client LOD sharing; Voxy is a client-only, OpenGL 4.6, GPU-driven renderer reported faster and lighter but with no rigorous benchmark found. Hard numbers on frame cost or bytes per column were not retrievable.

### Cited Findings
- DH 2.0.0 moved LOD storage from loose files to a SQLite database; 2.4.0 changed DB format v1 to v2 (adjacent data split into separate columns, "large load-speed gain"), switched to block compression and cut new DB size about 40%. — [DH 2.4.0 release](https://modrinth.com/mod/distanthorizons/version/2.4.0-b-1.20.4)
- DH 3.0.0 notes mention a fix to concurrent iteration of the QuadTree, so a quadtree is used internally; column layout not documented there. — [DH 3.0.0](https://modrinth.com/mod/distanthorizons/version/3.0.0-b-1.20.6)
- DH build uses LZ4 (Java) for compression and sqlite-jdbc; it needs JDK 25+ to build. — [DH repo Readme](https://gitlab.com/distant-horizons-team/distant-horizons/-/raw/main/Readme.md)
- DH stores only the LOD, not the full chunk (informal community answer). — [Q&A thread](https://answeroverflow.com/m/1229111649105874954)
- DH can send LOD terrain from a server when both sides run DH; Voxy is client-only and the project does not support servers. Voxy offers `/voxy import world` for existing worlds. DH draws with OpenGL or Vulkan; Voxy needs OpenGL 4.6. Advertised distances: DH 256+ chunks (example render distance 8 with mod distance 512); Voxy 512-chunk LOD distance in a screenshot caption. Newest releases: DH 29 Sep 2026, Voxy 0.2.20-beta 19 Oct 2026. — [minecrafthub comparison, checked 26 Nov 2026](https://minecrafthub.io/articles/distant-horizons-vs-voxy)
- Voxy: converts terrain to LODs as you explore; repo has an AsyncNodeManager managing a hierarchical node tree; Fabric build needs Sodium. Ecosystem: VoxyServer (a separate mod) voxelizes chunks into Voxy's format into a per-world server DB and sends LOD data to Voxy clients; Voxy SeedGen fills LODs from the world seed; Chunky pregeneration pairs with it. License All Rights Reserved. — [search summary of Voxy ecosystem](https://github.com/MCRcortex/voxy), [VoxyServer](https://modrinth.com/mod/voxyserver)
- Reports that Voxy is faster/more memory-stable than DH are anecdotal (video reviews, blogs); the "up to 10x faster" claim is uncited marketing. A commenter says DH's main cost is CPU LOD generation, not rendering. Both advertised at 4,096+ chunks as a hardware-limited ceiling. Voxy's own guidance: vanilla 8-12 chunks plus Voxy for the rest. — [comparison roundup](https://gurugamer.com/pc-console/distant-horizons-vs-voxy-the-ultimate-lod-mod-showdown-for-minecraft-26068), [Voxy guide](https://www.voxy-mod.com/voxy-or-distant-horizons/)
- DH generates terrain you have never visited (distant generation), costing CPU; Voxy WorldGen add-on does similar at a steady performance cost. — [comparison roundup](https://gurugamer.com/pc-console/distant-horizons-vs-voxy-the-ultimate-lod-mod-showdown-for-minecraft-26068)
- Aokana's authors characterise DH as aggregating voxels and regenerating meshes per chunk LOD, and argue mesh storage is costly and triangle counts add raster overhead (qualitative; no DH numbers measured). — [Aokana, arXiv 2505.02017 (2025)](https://arxiv.org/html/2505.02017v1)

### Inferences
- A server-side LOD DB (VoxyServer style) fed from the world generator or seed fits an authoritative-server design: the server owns far data, clients download it.
- Since DH's expensive part is CPU generation/meshing, a design with a deterministic generator plus compute-side GPU rendering (Voxy/Aokana style) moves cost off the CPU, matching the CPU-first ranking.

### Gaps
- Voxy's storage format, LOD level count, hierarchical occlusion details, and why it is faster: DeepWiki returned 429 and README 404; not read.
- DH per-column data format, LOD detail levels, transition/overdraw handling vs vanilla, the actual network protocol, and any 2.x to 3.x rendering changes: not found.
- Nvidium (mesh shaders), Sodium multi-draw/compact vertex format, Bobby, 2025-26 newcomers: not researched.
- Any measured ms/frame, VRAM or bytes per column for DH or Voxy: none found.

## Other voxel games and engines

### Takeaway
Little documented detail was retrievable. Veloren has a terrain LOD plus object (tree) LOD; godot_voxel documents octree/clipbox LOD with Transvoxel; Hytale quotes view distances of 192/384/768 blocks.

### Cited Findings
- Veloren 0.8 added LOD letting players see all world terrain at any view distance; a later LOD branch reworked shaders so far terrain looks natural and blends with near voxels (more shadow and texture); an object LOD system made trees visible far beyond view distance; TWiV 219 lists a new LoD transition and LoD reflection fixes. TWiV 27: chunks rendered rose from 136 to 766 at higher view distance. — [Veloren updates wiki](https://wiki.veloren.net/wiki/Updates), [TWiV 219](https://veloren.net/blog/devblog-219), [TWiV 27](https://ruttydm.itch.io/veloren/devlog/93679/this-week-in-veloren-27), [search summary](https://planet.freegamedev.net/?p=149481)
- godot_voxel: each LOD level has blocks twice the size; Octree streaming (single viewer, spherical) or Clipbox (concentric boxes, multi-viewer); Transvoxel stitches seams; vertex-shader transition mask smooths steps; LOD fading by pixel discard cross-fades parent/child. With mesh block 16: view_distance 256 for 4 LODs, 512 for 5, 1024 for 6 (block 32 saves one LOD). Blocky look at distance: saturate SDF to -1/1 and hard-edge shading. — [Voxel Tools docs](https://voxel-tools.readthedocs.io/en/latest/smooth_terrain/)
- Hytale (early access, Jan 2026): sources say baseline view distance 192 blocks, designed for 384, 768+ for high-end (one guide says 348, conflict); bandwidth 2 to 4 Mbit/s at 192 blocks and 6 to 10 Mbit/s at 480; chunks about 27 KB (32x32); server does all simulation. — [Insider Gaming](https://insider-gaming.com/hytale-system-requirements/), [PC Gamer](https://www.pcgamer.com/hardware/hypixel-studios-releases-the-pc-system-requirements-for-its-minecraft-lookalike-hytale-and-its-the-most-comprehensive-breakdown-ive-seen-in-a-long-time/)
- A voxel-engine developer notes cracks between voxel LOD meshes are the main obstacle to voxel LOD. — [godot_voxel issue / search result](https://github.com/Zylann/godot_voxel/issues/60)

### Inferences
- Hytale's 768-block ceiling is still far below the target (a 4 km radius planet, about 12.5 km of surface); no shipped block game found reaches the horizon without a separate LOD system.

### Gaps
- Not researched or not found: Vintage Story (only mods Farseer/Distant Vistas surfaced), Luanti, Hytale tech internals, Teardown, Enshrouded, Space Engineers 1/2, Astroneer, Ethan Gore, Douglas Dwyer, Gvox/Daxa, John Lin, Frozein, Xima, Unreal voxel plugin. Veloren's exact LOD data format/distances not found.

## Mesh-based LOD for cubes (downsampling, greedy meshing, seams)

### Takeaway
Binary greedy meshing is cheap enough (tens to ~200 us per 62^3 chunk) that CPU meshing of near and mid terrain is viable; per-LOD downsampling, skirts/stitching and geomorphing specifics were not sourced.

### Cited Findings
- Binary greedy meshing: single chunk 50-200 us; sample chunks 74 us single-threaded, 108 us in thread pool, on a Ryzen 3800X (a bit slower than a 5600X); chunks up to 64^3 including neighbours; 96x96 chunk demo (5952x5952 voxels) meshed in a few seconds multi-threaded. Each quad is 8 bytes with vertex pulling: first 4 bytes six 6-bit fields x,y,z,w,h (24 bits used by 6-bit values), last 4 bytes only 8 bits of voxel type used. — [cgerikj/binary-greedy-meshing](https://github.com/cgerikj/binary-greedy-meshing)
- godot_voxel handles seams with Transvoxel and a shader transition mask, and can cross-fade LODs by discard (see previous section). — [Voxel Tools docs](https://voxel-tools.readthedocs.io/en/latest/smooth_terrain/)
- Aokana's downsample rule for cubes: eight LOD n-1 chunks merge into one same-resolution LOD n chunk; a voxel is created if at least 2 of 8 children are non-empty (density 2) and its colour is the average of the children. — [Aokana](https://arxiv.org/html/2505.02017v1)

### Inferences
- Taking 8-byte quads at 8 bytes per face: a planet surface of 226 M columns at 1 m would be about 226 M top quads before greedy merging, so about 1.8 GB for tops alone at full detail; LOD (about 4x fewer per level) is mandatory. This is arithmetic on the cited format, not a measurement.

### Gaps
- Which block wins when downsampling (mode vs top-most), 2.5D heightmap vs 3D LOD tradeoffs, skirts vs stitching for cubes, clipmap vs octree comparison for cube meshes: no sourced answers found.

## Ray-marched / SVDAG far field

### Takeaway
Aokana (2025) shows a compute-only, no-hardware-RT hybrid on a Ryzen 5 5600X + RTX 3060 Ti at about 6 ms for roughly 10 billion voxels, but it does not support runtime edits.

### Cited Findings
- Structure: world split into 256^3 cubic chunks, each its own shallow SVDAG; nodes 8-40 bytes (32-bit header with 8-bit child mask and leaf count, then child pointers); bottom three layers are 4x4x4 leaves stored as 64-bit bitmaps; colours kept separately in DFS order, block-compressed (tolerance 0.05). — [Aokana](https://arxiv.org/html/2505.02017v1)
- LOD from the tree: LOD n chunk keeps 256^3 resolution while covering 2x extent per level; CPU implicit octree selects chunks with error = (ChunkSize x StreamingFactor) - distance to chunk centre; positive subdivides, negative loads; StreamingFactor 2.0 used. — [Aokana](https://arxiv.org/html/2505.02017v1)
- Pipeline (all compute, runs after the opaque pass of a forward pipeline): frustum chunk selection, 8x8 tile selection with previous-frame Hi-Z occlusion, ray march writing a 64-bit visibility buffer via InterlockedMax, Hi-Z rebuild plus retest of wrongly culled tiles, colour resolve. Visibility buffer: 24-bit depth, 3-bit normal, 13-bit chunk ID, 24-bit voxel XYZ. — [Aokana](https://arxiv.org/html/2505.02017v1)
- Numbers: 64K-resolution scene (about 10 billion voxels) about 6 ms average frame; VRAM 424 MB at 64K San Miguel vs HashDAG 3475 MB and SVDAG 2484 MB; 2x-4x faster than HashDAG above 32K (abstract claims up to 4.8x vs prior art, up to 9x memory reduction); max active chunks 575-975; disk is large (23 GB at 64K San Miguel) because all LOD levels are stored. Hardware: Ryzen 5 5600X, 64 GB RAM, RTX 3060 Ti, Unity 6, Vulkan, 10 random cameras. — [Aokana](https://arxiv.org/html/2505.02017v1)
- Runtime modification is not implemented; authors suggest dense arrays near the player (for Minecraft-like resolutions) with SVDAG for LOD 1+, or HashDAG-style persistent structures. — [Aokana](https://arxiv.org/html/2505.02017v1)
- Majercik et al. 2018: voxel billboards give rough visibility, ray-box intersection in the fragment shader gives precise visibility (bounding-box raster then trace); practical note that box tests need epsilon padding and loop guards. — [Aokana-search summary](https://arxiv.org/html/2505.02017v1), [gamedev.net thread](https://www.gamedev.net/forums/topic/670559-voxel-ray-tracing/5244440/)
- Vercidium publishes an open-source voxel ray marcher based on Amanatides-Woo DDA with block lookups kept inside the current chunk. — [Vercidium/voxel-ray-marching](https://github.com/Vercidium/voxel-ray-marching)

### Inferences
- Aokana's test machine (5600X; 3060 Ti is slightly below a 3070) matches the target hardware, and it needs only compute shaders plus 64-bit atomics (InterlockedMax on 64-bit; in wgpu this needs the SHADER_INT64 and atomic-64 features, which are not universally available; unverified for wgpu 30). Treat as a risk to check.
- The "no edits" limitation fits a hybrid: dense meshed chunks near the player (edits happen here), static DAG/LOD beyond; edits far away would need re-encoding of a 256^3 chunk's DAG.
- Aokana's test scenes were voxelized static meshes, not a spherical cube-sphere world; cube-face seams and curved LOD selection are untested.

### Gaps
- Costs of SVO/64-tree/brickmap far fields at 1440p on 3070 class, HashDAG edit costs, SSVDAG, 2024-26 follow-ups beyond Aokana, Gabe Rundlett/Ethan Gore/Douglas Dwyer numbers: not researched.

## Far-field colour, lighting, trees, and what breaks immersion

### Takeaway
Only Veloren's and godot_voxel's statements were found; no systematic developer or player survey of failure modes.

### Cited Findings
- Veloren improved far terrain by changing shaders to add more shadow and texture so low-detail terrain blends with nearby voxels; trees got a separate object LOD. — [search summary of TWiV LOD coverage](https://planet.freegamedev.net/?p=149481), [Veloren wiki](https://wiki.veloren.net/wiki/Updates)
- Aokana colours LOD voxels by averaging children (so distant colour is a blend, not a texture sample). — [Aokana](https://arxiv.org/html/2505.02017v1)
- Trees and mountains flicker in the background in many games because of LOD transitions (general statement from search summary). — [search summary](https://voxel-tools.readthedocs.io/en/latest/smooth_terrain/)
- godot_voxel notes LOD crack/hole risk and offers fade-by-discard to hide popping. — [Voxel Tools docs](https://voxel-tools.readthedocs.io/en/latest/smooth_terrain/)

### Inferences
- Expect the visible mismatches to be: averaged colour vs textured near blocks, missing baked AO/skylight on LOD, and canopy/tree silhouettes; each is a design issue for any chosen scheme.

### Gaps
- Per-column average colour techniques, baked far AO/skylight, far shadows, water, canopy as blocks vs impostors, player complaints: no sourced material found.

## Storage, streaming, edits

### Takeaway
DH stores LODs in SQLite with block compression and can share from server; VoxyServer builds a per-world server DB; Hytale chunks cost about 27 KB; Aokana keeps all LOD levels on disk and streams by an octree.

### Cited Findings
- DH SQLite store, v2 format about 40% smaller, optional LOD sharing from servers. — [DH 2.4.0](https://modrinth.com/mod/distanthorizons/version/2.4.0-b-1.20.4), [minecrafthub](https://minecrafthub.io/articles/distant-horizons-vs-voxy)
- VoxyServer: server voxelizes chunks into a per-world DB, clients receive LOD data automatically; SeedGen fills Voxy LODs from the seed. — [VoxyServer](https://modrinth.com/mod/voxyserver)
- Hytale: about 27 KB per 32x32 chunk, saved 5000x5000 world about 661 MB. — [ouiheberg / Insider Gaming summaries](https://insider-gaming.com/hytale-system-requirements/)
- Aokana: all LOD levels stored on disk (9x to 50x larger than its VRAM footprint), streamed by distance-error octree. — [Aokana](https://arxiv.org/html/2505.02017v1)

### Inferences
- With a deterministic world generator, far LOD can be generated server- or client-side from the seed (as Voxy SeedGen does) and only edit deltas need syncing; this is the cheapest path on the wire.

### Gaps
- DH protocol, bytes per column in DH/Voxy, how LOD is updated after edits in either mod: not found.

---

# SECOND PASS (appended 2026-11-30)

Method note: "READ" = I fetched the page and a summariser returned its content; "SNIPPET" = only a search-result excerpt. WebFetch answers come from a small model, so verbatim bit layouts could not be verified. Direct GitLab/GitHub raw source files (DH `FullDataPointUtil.java`, Voxy README, Voxy source) returned 404; DeepWiki 429; web.archive.org blocked. So DH and Voxy internals below come from secondary descriptions and are marked as such.

## P1. Distant Horizons internals

### Takeaway
No primary source for DH's bit layout was reachable. A third-party port's README (describing the original's behaviour) gives the structure: columns of runs, 64-block leaf sections merged up a 2x2 quadtree to 16,384 blocks, per-run boxes meshed with face culling. Edit updates and the network protocol remain undocumented in what I could read.

### Cited Findings
- (READ, third-party README of a Rust port, so a secondhand description of DH, date unknown) Each loaded chunk becomes columns of runs; each run holds block, biome, height, block light and sky light. Chunks merge into 64x64-block leaf sections, propagated up a quadtree to sections 16,384 blocks wide (so 9 section widths, 64 to 16,384; derived). Each level merges 2x2 columns into one. Detail by distance follows log(distance/unit)/log(base) with five horizontal-quality presets (Lowest..Extreme, Medium default); LOD render distance options 64/128/256/512/1024 chunks, default 256 (4,096 blocks). Render colour bits hold the block ID, not an averaged colour; merging compares IDs; a parent column is overwritten by a 2x2 merge only when all four children have data. The README does not say which block wins in a merge. — [denizsahin7744/distant-horizons-for-horizon-client](https://github.com/denizsahin7744/distant-horizons-for-horizon-client)
- (same source) Meshing: each run drawn as a box; tops/bottoms culled against runs above/below; side faces cut where the neighbour column covers them and lit by the light they face; coplanar faces merged; hidden runs culled; dark underground runs removed (cave culling); no skirts mentioned. Chunks you have visited replace generated data; unvisited sections come from the world generator in singleplayer/LAN; storage is one zlib file per section under the world's DistantHorizons folder. Networking not ported. — same source
- (SNIPPET) DH builds LODs on background CPU threads from visited chunks; with Distant Generation on, a server sends LODs for chunks the player never visited; a separate "vertical quality" setting controls detail of tall structures. — [distanthorizonsguide.com](https://distanthorizonsguide.com/about)
- (SNIPPET) DH changelog lists "Server support, Server LOD generation, Server multiverse handling, dedicated and LAN servers"; forum posters say by default a server tries to generate and send LODs for every client request unless limited by config; separate client and server TOML files exist. Exact rate-limit key names not confirmed. — [DH changelog](https://modrinth.com/mod/distanthorizons/changelog?page=2) (the page itself returned no entries), [forum thread](https://www.answeroverflow.com/m/1397896666387972146)
- (READ) A protocol for Voxy by a third party (VoxyServer): server voxelizes chunks into the LOD format on chunk load (`generateOnChunkLoad` default true) into a per-world folder; streams sections in a spiral around each player; `sectionsPerPacket` default 50, `maxSectionsPerTickPerPlayer` default 10, `tickInterval` default 5 ticks, `lodStreamRadius` default 256 chunks; clients may lower but not raise the server caps; `dirtyTrackingEnabled` default true re-voxelizes edited sections and pushes them, flushed every 40 ticks (2 s). Section size, packet format and compression are not stated. — [VoxyServer README](https://github.com/poosmacker/voxyserver)

### Inferences
- A reasonable protocol for a game with a deterministic generator: stream per-section LOD in a spiral at a capped rate (VoxyServer defaults give about 10 sections per player per 5 ticks, i.e. about 40 sections/s at 20 TPS), and re-send only edited sections on a 2 s flush. This is a design pattern, not DH's documented behaviour.

### Gaps
- DH's actual data-point bit layout, which block/colour wins at downsampling, how block edits invalidate LODs, the real server protocol and rate-limit keys: not retrievable (source 404). Needs the `distant-horizons-core` source read directly.

## P2. Voxy internals

### Takeaway
Confirmed Voxy details are architectural only: hierarchical traversal and culling in compute shaders feeding multi-draw-indirect, a node tree with an async node manager, RocksDB/LMDB-backed sectioned storage with a dirty-save queue. Quad format, section size, mip rule and memory per area were not found.

### Cited Findings
- (SNIPPET, forks' READMEs) OpenGL 4.6 pipeline using multi-draw indirect and hierarchical occlusion culling; compute shaders do hierarchical traversal, LOD selection and culling, then an indirect draw path; one Vulkan fork says hierarchical occlusion culling is not yet ported. — [Vulkan fork](https://github.com/LeSynz/voxy-vulkan-fork), [NeoForge fork](https://github.com/dipeshio/neovoxy-lod-renderer)
- (SNIPPET, auto-generated wiki, verify against source) WorldEngine manages section storage, the LOD hierarchy and dirty tracking; ActiveSectionTracker keeps an active HashMap plus LRU; default storage RocksDB (LMDB, Redis alternatives); SectionSavingService persists dirty sections with a soft queue limit of 5000. — [DeepWiki Voxy](https://deepwiki.com/MCRcortex/voxy) (page 429; content via search summary)
- (READ, an Apple-Metal port's migration doc of Voxy 0.2.x) Compute stages: node manager and cleaner, hierarchical occlusion traversal producing the render list, draw-command prep/prefix-sum/translucent generation; render opaque, temporal, translucent; levels 0-4 in the debug tint (so at least 5 LOD levels); coarse cells end on multiples of 2^L so their tops sit 0 to 2^L-1 blocks above the true surface; frustum margin 96 blocks; LOD is hidden inside loaded vanilla terrain by rasterising loaded-chunk AABBs into a depth mask; geometry arena default RAM/16 clamped to 1-4 GB, about 440 MB of real geometry in measured sessions; allocation granule 128 elements; node cleaner evicts when under 256 MB free; GPU draw counts read back to avoid 150k-450k no-op draws per frame; LOD path uses 4x MSAA by default; about 111 fps on an Apple M4 (not comparable hardware). — [Voxy Metal migration doc](https://github.com/srjefers/voxy-mseries-support/blob/dev/docs/METAL-MIGRATION.md)

### Inferences
- Why cheaper than DH (inference only): Voxy stores voxel sections and builds/culls on the GPU, while DH meshes boxes on CPU threads; the reported frame advantage is consistent with moving traversal, culling and draw generation into compute. No source states this causal claim.
- The 0 to 2^L-1 block height error for coarse cells is a concrete artefact to expect from power-of-two mip LOD of heights.

### Gaps
- Voxy section dimensions, per-voxel encoding, mip downsample rule, quad bit layout, per-area memory: not found. Nvidium and Sodium vertex formats also not found (searches returned generic mesh-shader pages; Nvidium needs Turing+ NVIDIA GPUs and disables itself under Iris shaders; SNIPPET only).

## P3. Downsampling, 2.5D vs 3D, seams, trees and colour consistency

### Takeaway
Best sourced results: Terasology's independent per-LOD generation (half resolution, double size, overlap for AO), a hobby planet renderer's skirts-over-stitching plus 8-angle tree impostors with frame numbers, and Veloren's sprite LOD constants. No source states a "which block wins at 2x" rule.

### Cited Findings
- (READ, Terasology blog, undated, circa 2020-21) Each LOD level generates chunks at half resolution and twice the size; up to 10 levels (9 and 10 look near-identical); LOD chunks are generated independently and only the mesh is kept, on the GPU (little main memory); lighting approximated by giving sunlight to near-top blocks; each LOD chunk is generated slightly larger so neighbouring meshes overlap (helps AO, face culling and scale gaps); making all outside faces visible was rejected (exposed too much underground); no edits on LOD chunks. — [Terasology LOD blog](https://terasology.org/blog/tera-spotlight-extreme-view-distances-with-lod-chunks/)
- (READ, Dec 2025 blog; heightfield terrain, not a block game) Terrain chunks get a skirt of quads hanging from the edges with normals copied from adjacent vertices, chosen over stitching meshes as simpler and enough. View distance 5 km to about 25 km; 8 m terrain resolution; a 50x50 km patch is about 39 M triangles; trees cost about 15 ms near a rainforest (about 40 fps); 8-angle pre-rendered tree impostors (colour/alpha and normals) restored about 130 fps; target RX 7600 at 150-200 fps. Cracks are only a few pixels but very visible in motion; the impostor-to-geometry switch stays noticeable, partly because impostors cast smaller shadows. — [Around the World pt 28](https://frozenfractal.com/blog/2025/12/12/around-the-world-28-scaling-up/)
- (READ, Veloren voxygen source docs) Sprites have 5 LOD levels with scales 1.0/0.8/0.6/0.4/0.2 chosen by distance fractions 0.15/0.35/0.5/0.75 of `sprite_render_distance`; `NEVER_CULL_DIST` = 3 chunks draws all levels to avoid cull pop; a comment states chunks are allowed to pop in; finished-mesh uploads limited to `CHUNKS_PER_SECOND` = 240, pending chunks ordered by distance; mesh worker threads = n-4 on 8+ cores. No far-terrain LOD in this file. — [Veloren terrain/mod.rs](https://docs.veloren.net/src/veloren_voxygen/scene/terrain/mod.rs.html)
- (READ) godot_voxel: for an intentionally blocky look at distance, saturate SDF to -1/1 and use hard-edged shading; the 16-bit SDF default keeps gradients usable at larger LODs (8-bit gets clamped and looks blocky). — [Voxel Tools docs](https://voxel-tools.readthedocs.io/en/latest/smooth_terrain/)
- (READ, community thread; no developer statements) Vintage Story community notes a "snapshot of a chunk" LOD goes stale because terrain changes by itself (seasonal colour, snow); VS fully simulated view distance up to 1536 blocks; staff reportedly toyed with ultra-low-res terrain for very high view distances (a summer 2023 image). — [VS forum thread](https://www.vintagestory.at/forums/topic/12204-distant-horizons-minecraft-mod-for-vintage-story/)
- (SNIPPET) Space Engineers 2 (VRAGE3): GPU-driven pipeline with tessellated terrain; an Oct 2025 dev diary says voxel material transitions hold at every distance and LOD level; flora draw distance extended; an unverified user report of 9.25 GiB render memory after heavy digging in a tech-preview build. SE1's VRAGE page lists multiple voxel LOD transition levels. — [Marek's dev diary Oct 2025](https://blog.marekrosa.org/2025/10/mareks-dev-diary-october-9-2025/), [Keen VRAGE](https://keenswh.com/vrage)

### Inferences
- Skirts are the cheap CPU option and match the dev's finding for heightfield chunks; for cube LODs a skirt is a vertical wall under each LOD edge that also hides T-junctions.
- With a deterministic generator, far LOD can be regenerated from the generator (Terasology approach, Voxy SeedGen) rather than snapshotted from loaded chunks, avoiding the Vintage Story staleness problem; edits then override via a delta layer.
- Trees: Veloren (object LOD) and the planet blog (billboard impostors) treat trees as a separate layer; the switch artefact is the known failure mode.

### Gaps
- Which block wins at 2x (mode vs top-most vs priority list): no source. Aokana's rule (at least 2 of 8 children non-empty, average colour) is the only stated cube rule. 2.5D vs 3D LOD tradeoffs, baked far AO/skylight methods, Veloren's far-terrain and tree LOD internals: not found.

## P4. Ray-marched far field

### Takeaway
Measured 64-tree data is memory per voxel and cycles per ray on an integrated GPU, not frame times; Aokana remains the only sourced end-to-end timing. Edit costs of compressed structures are qualitatively "hard"; no numbers retrieved.

### Cited Findings
- (READ, Oct 2024) 64-tree nodes are 12 bytes (1-bit leaf flag, 31-bit child pointer, 64-bit child mask); about 0.19 bytes/voxel theoretical vs about 0.57 for ESVO; Bistro at about 8k resolution (358.33 M voxels, materials off) is 224.1 MB vs 368.0 MB for ESVO (about 0.62 vs about 1.02 B/voxel measured); traversal in compute shaders (Slang), no hardware RT; per-ray cost on the author's laptop iGPU at 4k: 16903 to 8896 cycles with ancestor memoization, 7052 with 2^3 empty-cell coalescing, 6358 with octant mirroring; one SVO traversal up to 60% slower than simpler hierarchical grids; DAG dedup is less effective on 64-trees; edits need a pool allocator and a split-along-path insert (not implemented); recommends many smaller trees under a top-level grid to ease streaming. — [dubiousconst282 guide](https://dubiousconst282.github.io/2024/10/03/voxel-ray-tracing)
- (READ) Hybrid voxel formats paper: Ryzen 7 2700X, RTX 2060 Super, grids 2048^3 and 512^3; hybrids up to 4.7x smaller with whole-level dedup (Hairball); R(3,3,3)G(8) and R(4,3,4)G(7) always Pareto-optimal at 2048^3; construction only, no edit costs; no absolute fps in text. — [arXiv 2410.14128, Oct 2024](https://arxiv.org/html/2410.14128v1)
- (SNIPPET) HashDAG (Careil, Billeter, Eisemann, Eurographics 2020): keeps the DAG intact and attaches modifications, garbage-collected; traversal overhead; later work (Molenaar and Eisemann 2024) says HashDAG edits run on the CPU at interactive, not real-time, rates. — [HashDAG paper page](https://research.tudelft.nl/en/publications/interactively-modifying-compressed-sparse-voxel-representations)
- (READ, Teardown dev blog, Dec 2024) The new in-development engine splits shapes into 8x8x8 chunks tracked by a 3D bitmap (the old format was dense); uses Vulkan hardware ray tracing with intersection shaders (so not a no-RT design), importance sampling and DLSS Ray Reconstruction; no numbers. — [Voxagon year summary](https://blog.voxagon.se/2024/12/29/year-summary.html)
- (SNIPPET) An NVIDIA paper notes 16^3 or 32^3 bricks waste memory unless the data is truly volumetric. — [NVIDIA ESVO paper](https://nvidia.com/docs/io/88972/nvr-2010-001.pdf)
- (SNIPPET) Majercik 2018: billboard rough visibility, then ray-box in the fragment shader; practical advice: pad boxes with an epsilon and guard against infinite loops. — [GameDev thread](https://www.gamedev.net/forums/topic/670559-voxel-ray-tracing/5244440/)
- Aokana numbers (about 6 ms at roughly 10^10 voxels, 424 MB VRAM, RTX 3060 Ti + Ryzen 5 5600X) are in the first-pass section above.

### Inferences
- A 4 km-radius planet is about 226 M surface columns, within one order of magnitude of Bistro's 358 M voxels (224 MB as 64-tree); a surface shell as 64-trees plus coarse LOD plausibly costs a few hundred MB to low GB. Inference from the cited bytes/voxel, not a measurement.
- Consistent hybrid recommendation: dense/meshed chunks near the player where edits happen (the Aokana authors' own suggestion), static tree/DAG beyond, rebuilt per chunk on edit. Cube-sphere grids are untested in every source.

### Gaps
- Douglas Dwyer (Octo), Ethan Gore, Gabe Rundlett, John Lin, Frozein, Jacco Bikker brickmaps: searches surfaced only pointers (Dwyer's YouTube; Rundlett's gvox_engine README says not usable yet); no numbers. No sourced numbers for the "rasterise chunk box then DDA in fragment shader" approach at 1440p on mid-range GPUs. HashDAG numeric edit speeds not retrieved. Teardown talks not reached.

## P5. Other shipped games (brief)

### Cited Findings
- (SNIPPET) Hytale (Jan 2026 early access): 192-block default, 384 designed, 768+ high-end; about 27 KB per 32x32 chunk (see first pass). — [Insider Gaming](https://insider-gaming.com/hytale-system-requirements/)
- (SNIPPET) Luanti: no far-view LOD proposal found. Enshrouded: no developer statement on LOD/view distance found, only player requests for a render distance setting. Astroneer: not found.
- (SNIPPET) A Proven Lands dev post (page returned 403) is summarised as saying crack/hole handling between voxel LOD meshes is the main difficulty.

### Gaps
- See the consolidated list below.

## UPDATED REMAINING GAPS (whole note)
1. Primary-source internals still missing: DH data-point layout, downsample rule, edit invalidation, protocol; Voxy section size, quad format, mip rule, memory per area; Nvidium and Sodium vertex formats. Fix by cloning the DH core and Voxy (dev branch) repos and reading `FullDataPointUtil`, `DhApiTerrainDataPoint`, Voxy `WorldEngine`, `ActiveSectionTracker` and the occlusion traverser directly.
2. No sourced answer on which block wins at 2x for cubes, 2.5D vs 3D LOD tradeoffs, or far AO/skylight baking.
3. No measured 1440p numbers for brickmap, SVO, 64-tree or box-raster-then-DDA on mid-range GPUs; no HashDAG edit timings; hobby-engine devlogs (Dwyer, Gore, Rundlett, Lin, Frozein, Bikker) and Teardown talks not reached.
4. Luanti, Enshrouded, Astroneer and Space Engineers 2 far-terrain tech: nothing documented found; Vintage Story only community opinion.
5. wgpu feasibility of 64-bit atomics (Aokana's visibility buffer) and multi-draw-indirect-count: unverified for wgpu 30.
