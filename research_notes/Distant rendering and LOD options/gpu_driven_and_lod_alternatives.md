# GPU-driven geometry and alternatives to discrete LOD (state as of 2026-11-30)

Scope note: about 16 tool calls were used. Search snippets and one fetch (wgpu changelog, first 100k of 410k chars) are partial. Anything not backed by a link is in Inferences or Gaps, not Cited Findings.

## 1. Virtualised geometry: Nanite, meshoptimizer clusterlod, Bevy meshlets, others

### Takeaway
The open, usable pieces are meshoptimizer (cluster DAG building, clusterlod.h) and Bevy's meshlet code (Rust/wgpu, software raster via 64-bit visbuffer atomics, no mesh shaders). Both target dense meshes. Nanite Foliage (experimental) shows Epic itself needed voxels, assemblies and skinning to make vegetation work with clusters. For blocky low-poly box models, cluster LOD has little to gain.

### Cited Findings
- meshoptimizer's `clusterlod.h` is a single-header example that builds Nanite-style cluster LOD hierarchies, citing Karis's Nanite talk and using `meshopt_buildMeshletsSpatial/Flex` and `meshopt_partitionClusters` — [clusterlod.h](https://raw.githubusercontent.com/zeux/meshoptimizer/master/demo/clusterlod.h)
- Zeux (2025-09-30): DAG of clusters of up to 128 triangles; groups of neighbouring clusters simplified with boundary edges locked then re-split; a cluster is swapped for a coarser one only if the resulting visual error is under 1 pixel, hidden by TAA or temporal filters. The runtime selection structure (hierarchical acceleration structure) is NOT in clusterlod.h; the `vk_lod_clusters` sample builds it — [zeux.io](https://zeux.io/2025/09/30/billions-of-triangles-in-minutes/)
- Build cost (Ryzen 7950X, 16C/32T): 1.64B triangles (36 GB glTF) went from about 9m20s to about 2m35s after optimisation; peak RAM 45-60 GB; render of that scene 16 ms raster / 26 ms raytrace on an RTX 3050 8 GB — [zeux.io](https://zeux.io/2025/09/30/billions-of-triangles-in-minutes/)
- Bevy meshlet (jms55, 2025-03, Bevy 0.16 post): METIS triangle clustering for DAG quality, visibility buffer as an R64Uint/R32Uint storage texture packing depth + cluster ID + triangle ID written with texture atomics (needs wgpu/naga atomics on storage textures), two-pass depth resolve, custom compute clear; one change gained about 0.42 ms in a very simple demo scene (hardware not stated); culling called the biggest bottleneck; mesh shaders not mentioned — [jms55 0.16 post](https://jms55.github.io/posts/2025-03-27-virtual-geometry-bevy-0-16)
- Bevy 0.15 post: a software rasteriser was added for small clusters, expecting almost all clusters to be software rasterised; the author earlier avoided this scheme for lacklustre performance — [jms55 0.15 post, via search snippet](https://jms55.github.io/posts/2024-11-14-virtual-geometry-bevy-0-15)
- Bevy docs: the meshlet renderer scales better with dense geometry and overdraw but is slower than the standard renderer with small amounts of geometry and overdraw — [Bevy MeshletPlugin docs](https://dev-docs.bevyengine.org/bevy/pbr/experimental/meshlet/struct.MeshletPlugin.html)
- Bevy release note on BVH culling (PR #19318): cost of rendering made nearly independent of scene geometry (which release it shipped in not confirmed; the page itself returned 410 on fetch) — [release note via search](https://cocalc.com/github/bevyengine/bevy/blob/main/release-content/release-notes/meshlet-bvh-culling.md)
- Nanite Foliage (UE docs, shown as 5.9 docs; experimental in 5.7): assemblies instance repeated parts (up to 65k part instances; example tree 3.5 GB to about 29 MB); distant geometry converted to near-pixel voxel bricks (clusters of up to 128 4x4x4 bricks) used only when voxels give lower simplification error; wind via bone hierarchies instead of world-position offset, with skinning switched off below a screen-size threshold (default 0.1); about 0.1 ms GPU for 100,000 updating bones; Virtual Shadow Maps need animation disabled at distance; on platforms without Nanite parts merge into one simplified fallback mesh; "likely to change or be removed" — [Epic docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-foliage), [5.7 forum summary](https://forums.unrealengine.com/t/ue5-7-nanite-foliage-character-interaction-support-and-future-direction/2698270)
- Epic's own Fortnite tech blog: trees converted to Nanite had canopies thinning/going bare at distance from simplification; Fortnite uses upper-hemisphere octahedral impostors for trees when Nanite is off — [Fortnite Nanite blog](https://www.unrealengine.com/tech-blog/bringing-nanite-to-fortnite-battle-royale-in-chapter-4), [Impostor baker docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine)
- Forum reports: masked foliage makes Nanite's visibility buffer expensive; a thread argues Epic overstates Nanite's benefits vs overdraw-focused LODs (methodology unconfirmed) — [forum](https://forums.unrealengine.com/t/nanite-performance-is-not-better-than-overdraw-focused-lods-test-results-epics-documentation-is-dangering-optimization/1263218/428)
- Other open implementations exist (jglrxavpok blog 2024-01, guilblack "Nanite-style hierarchical meshlet LODs 101", three-virtual-geometry); not read in depth — [jglrxavpok](https://jglrxavpok.github.io/2024/01/19/recreating-nanite-lod-generation.html), [guilblack](https://guilblack.github.io/)

### Inferences
- Cluster-LOD pays off where triangles approach pixel size and overdraw is high (scanned/dense meshes). A box model of tens of triangles per part fits in one or two clusters, so there is no DAG to climb; the useful parts are only the culling infrastructure and, at distance, merging many models into coarse proxies (which a DAG does automatically only if models are merged into one mesh first).
- Bevy's meshlet path is a dependency-worthy reference, not a drop-in: it is experimental, needs storage-texture 64-bit atomics (see section 2), and its own docs say it loses on small scenes.
- For blocky content a simple custom hierarchy (per-model merged proxy boxes, voxel/box simplification) beats general mesh simplification because blocks stay axis-aligned and simplification can be done by merging boxes.

### Gaps
- Nanite 5.4-5.7 tessellation/skeletal numbers, Unity 6 GPU Resident Drawer figures and any Unity virtual geometry plan, Godot automatic mesh LOD plans: not searched/fetched. Bevy 0.17/0.18 status and Scthe's and LVSTRI's implementations not confirmed.
- Original Karis SIGGRAPH 2021 content was not fetched here; cited only via the meshoptimizer lineage.

## 2. What wgpu 30 supports

### Takeaway
wgpu 30.0.0 (2026-07-01) has mesh shaders on Vulkan, DX12 (HLSL writer completed) and Metal, but still behind `EXPERIMENTAL_MESH_SHADER`; multi-draw-indirect-count, 64-bit atomics, binding arrays, subgroups and timestamps exist as native-only features. Ray queries are Vulkan only and experimental.

### Cited Findings
- `MULTI_DRAW_INDIRECT_COUNT`: draw count from GPU buffer; DX12, Vulkan 1.2+ (or VK_KHR_draw_indirect_count); native only — [wgpu Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)
- `INDIRECT_FIRST_INSTANCE`: needed for nonzero first_instance in indirect draws; Vulkan, DX12, Metal, WebGPU — same page
- `EXPERIMENTAL_MESH_SHADER`: Vulkan (VK_EXT_mesh_shader), DX12, Metal; "Naga codegen works only on Vulkan" per this docs snapshot (the changelog says v30 added DX12 HLSL writer and Metal/WGSL, so the docs line may be stale); experimental, native only — same page; [changelog](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md)
- Mesh-shader draw APIs: `draw_mesh_tasks_indirect`, `multi_draw_mesh_tasks_indirect`, `..._count` need the matching indirect feature; queries unsupported with mesh shaders — [wgpu mesh_shading docs](https://wgpu.rs/doc/wgpu/documentation/extensions/mesh_shading/index.html)
- Changelog v30.0.0 (2026-07-01): granular mesh shader limits, Metal full mesh shader support incl. WGSL, DX12 HLSL writer completing mesh shaders, Metal bindless storage buffers, procedural AABB BLAS, SPIR-V output for ray tracing pipelines. Unreleased: workgroup zero-init polyfill for task/mesh shaders on AMD proprietary driver, multiview mesh limits, ray tracing invocation reordering/`hit_object`, ray query bindings disallowed in some context (#10832; meaning unclear), pass timestamps fix. v29.0.0 (2026-03-18): `wgpu_binding_array` WGSL enable, DX12 partially-bound binding array fix — [changelog](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md)
- `EXPERIMENTAL_RAY_QUERY`: Vulkan, native, experimental — [Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)
- 64-bit atomics: `TEXTURE_INT64_ATOMIC` (R64Uint min/max; Vulkan VK_EXT_shader_image_atomic_int64, DX12 SM6.6+, Metal MSL 3.1+) and `SHADER_INT64_ATOMIC_MIN_MAX` (buffers; Vulkan, DX12 SM6.6+, Metal) — same page
- Binding arrays: `TEXTURE_BINDING_ARRAY` (DX12, Metal, Vulkan), `BUFFER_BINDING_ARRAY` (Vulkan), `PARTIALLY_BOUND_BINDING_ARRAY` (Vulkan, DX12) — same page
- `TIMESTAMP_QUERY` (pass boundaries; all native + WebGPU) and `TIMESTAMP_QUERY_INSIDE_PASSES` (Vulkan, DX12, Metal on AMD/Intel) — same page
- `SUBGROUP` (Vulkan, DX12, Metal, native only) — same page

### Inferences
- A GPU-driven pipeline (compute culling + `multi_draw_indirect_count`) and a Bevy-style software rasteriser (TEXTURE_INT64_ATOMIC or buffer atomics) are available on RTX 3070 via Vulkan/DX12 with no vendor API. Mesh shaders are possible but experimental; the 3070 supports them in hardware.
- All of these are optional device features; the engine must feature-detect and keep a fallback.

### Gaps
- Versions 24-28 changelog entries and the full 29/30 text beyond the first 100k characters were not read; exact first release of each feature not confirmed. Whether `multi_draw_indirect` (non-count) is core or a feature in 30 not confirmed (it is a feature flag in earlier releases; not re-verified).

## 3. GPU-driven pipeline (culling, MDI, visibility buffer)

### Takeaway
Concrete measured gains from Activision, Ubisoft, Alan Wake 2, Sodium-like renderers were not retrieved. The Bevy evidence shows GPU-driven culling is the dominant cost to engineer and that visibility-buffer clustering loses on small scenes.

### Cited Findings
- Bevy: culling was the biggest bottleneck (0.16), later addressed with BVH culling; meshlet renderer slower with small geometry counts — see section 1 sources.
- Unity's guidance on rendering many objects (GPU Resident Drawer / instancing) exists as a blog; not read — [Unity blog](https://unity.com/blog/rendering-at-scale-efficient-strategies-for-massive-object-counts)

### Inferences
- For boxes with simple pixel-textured materials, a forward pass with GPU culling and instance buffers, not a visibility buffer, is the likely sweet spot; no source gives a measured comparison.
- Because the game will be CPU-bound, moving instance transforms, culling and LOD choice to compute (instances live in a GPU buffer, updated by deltas) is the main CPU win; this is engineering judgement, not a cited result.

### Gaps
- Haar/Aaltonen 2015, Wihlidal, Assassin's Creed Unity numbers, Alan Wake 2 mesh shader gains, Vulkan-guide chapter: not retrieved.

## 4. Impostors, HLOD, far trees and blocky content

### Takeaway
Octahedral impostors remain Fortnite's shipping answer for far trees without Nanite; Nanite voxel foliage is the experimental replacement. For blocky trees the best-supported approach is a merged low-box proxy plus impostor, not generic simplification.

### Cited Findings
- Fortnite: upper-hemisphere impostors for all trees when Nanite is off; a developer report cites a 12x12 view layout for main pine and 8x8 for small trees, about 500k triangles saved in one scene — [Impostor baker docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine), [Unity forum thread](https://discussions.unity.com/t/hlod-streaming-octahedral-impostors-using-megacity-subscenes/742223)
- Forum opinion: octahedral impostors look better than Nanite meshes at a distance and are much faster; mixing non-Nanite trees with Nanite hurts — [forum](https://forums.unrealengine.com/t/trees-for-far-far-away/795892/3)
- Ghost of Tsushima grass (Wohllaib, GDC 2021): blades widen in view space and are fewer at distance (twice as wide, half as many, per a forum summary); LOD blends by moving vertices rather than popping; 15 vs 7 vertex versions and about 83,000 blades at about 2.5 ms are from secondary sources — [GDC Vault](https://gdcvault.com/play/1027214/contactUs), [Godot reimplementation](https://github.com/2Retr0/GodotGrass)
- Nanite voxels keep tree volume at range instead of thinning — Epic docs above.

### Inferences
- Blocky trees: voxel-level merge (each tree reduces to fewer, larger boxes, then to a coloured volume) behaves like Nanite voxels but is trivial because the source is already boxes. At far range, bake canopy colour into a planet-scale low-resolution colour layer.
- Per-instance impostor atlas for few tree kinds is cheap (one quad per tree, instanced); the failure mode is parallax/lighting mismatch with a moving sun, which needs baked normals/depth and runtime relight.

### Gaps
- Horizon Zero Dawn / Forbidden West vegetation talks, SpeedTree LOD, Unreal HLOD numbers not retrieved.

## 5. Invisible transitions and what players notice

### Takeaway
Dithered/stochastic cross-fade with TAA is the standard cheap transition; the 1-pixel error threshold is the figure experienced developers quote. I found no perception study.

### Cited Findings
- Cesium (2022): dithered opacity-mask LOD transition works best with TAA, which blends the two over frames; costs much less than translucency (no overdraw, sorting, extra lighting, or occlusion-culling harm) — [Cesium](https://cesium.com/blog/2022/10/20/smoother-lod-transitions-in-cesium-for-unreal/)
- NVIDIA: stochastic LOD is a cross-dissolve assigning pixels randomly to near or far LOD; downside, warp divergence in ray tracing and only 8 transition levels from 8-bit masks — [NVIDIA](https://developer.nvidia.com/blog/implementing-stochastic-lod-with-microsoft-dxr)
- Zeux: switch when error under 1 pixel, hidden by TAA — [zeux.io](https://zeux.io/2025/09/30/billions-of-triangles-in-minutes/)
- Popping is defined as abrupt LOD switches; alpha-blended transitions reduce it — [Wikipedia](https://Www.wikipedia.org/wiki/Popping_(computer_graphics))
- Ghost of Tsushima blends grass LODs by vertex shifting (geomorph) — see section 4.

### Inferences
- With a blocky pixel-art look, TAA ghosting/blur is the concern; a dithered fade is fine without TAA if the pattern is fine enough and animated blue noise, but the noise is visible at 1x resolution. Geomorphing (boxes shrinking to zero thickness before vanishing) and fog hand-over avoid this entirely.
- Hysteresis (switch-in threshold different from switch-out) is standard practice; no source retrieved.

### Gaps
- No perception study (Luebke etc.) found on popping vs low detail vs shimmer, nor an accepted "invisible" threshold beyond the 1 px figure. Alpha-to-coverage, progressive meshes/POP buffers not searched.

## 6. Aliasing, shimmer and upscalers

### Takeaway
FSR 3 is MIT-licensed; FSR 4 source appeared by accident and was pulled; XeSS stays closed. No wgpu integration was found.

### Cited Findings
- FSR 3 source released under MIT with DX12/UE5 samples; FSR 3.1.5 and older open on GitHub — [HotHardware](https://hothardware.com/news/amd-fsr3-source-release), [Tom's Hardware](https://www.tomshardware.com/pc-components/gpus/amd-releases-fsr-3-source-code-for-directx-12-and-unreal-engine-5-game-developers-aiming-to-increase-interest-and-adoption)
- FSR 4 source briefly marked open source under MIT then withdrawn; AMD hints at eventual open-sourcing minus core tech — [PC Gamer](https://www.pcgamer.com/hardware/graphics-cards/amd-suggests-that-fsr-4-will-eventually-be-open-sourced-bar-the-core-technology-as-part-of-its-long-term-plan)
- XeSS: promised open source, not released (as reported) — [Tom's Hardware / PC Gamer coverage above](https://www.pcgamer.com/hardware/graphics-cards/amds-fsr-4-open-source-whoopsie-daisy-may-be-harder-to-take-back-than-initially-thought-thanks-to-the-inclusion-of-a-difficult-to-revoke-mit-license)

### Inferences
- FSR 1 (spatial, simple, MIT) is portable to WGSL by hand; FSR 2/3 temporal needs motion vectors and jitter and a port of HLSL/GLSL shaders; heavy for one developer. For a pixel-art blocky game, native-resolution rendering with MSAA/own-TAA is the likelier choice.

### Gaps
- Toksvig/LEAN/Kaplanyan, minimum-size clamping, coverage fading, VRS, mip bias/anisotropy specifics: not researched. wgpu has no VRS feature found in the fetched pages.

## 7. LOD for non-geometry (animation, factories, particles, lights, shadows)

### Takeaway
Little retrieved. The strongest cited technique is Nanite skinning's rule: stop animating below a screen-size threshold. Dyson Sphere Program evidence is from mods and unverified community posts.

### Cited Findings
- Nanite skinning switches off at a screen-size threshold; 100,000 bones about 0.1 ms GPU — [Epic docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-foliage)
- DSP mod SphereOpt: instancing shell hexagons with one draw call per layer, culling and LOD for frames/nodes; 5,240-shell test from 18 fps to about 85 fps — [Thunderstore SphereOpt](https://thunderstore.io/c/dyson-sphere-program/p/Andy/SphereOpt/)
- DSP developers' official multithreading log (CPU side, up to 88% gain) — [GPUOpen](https://gpuopen.com/learn/dyson-sphere-program-new-multithreading/)
- A Bilibili post describes GPU instancing of pre-baked building animations in DSP (author unverified) — [Bilibili](https://www.bilibili.com/read/cv9070200)

### Inferences
- Thousands of machines: instance buffers with per-instance animation phase and a vertex-animation approach (animation computed in the shader from time + state) removes per-machine CPU work; far machines drop to static proxies.

### Gaps
- Factorio FFF, Satisfactory, clustered lighting, particle LOD, shadow cascades/VSM/far shadows: not researched.

## 8. Gaussian splatting, neural LOD, SDF/voxel proxies

### Takeaway
3DGS LOD is research and geospatial tooling in 2026; no shipped game use was found.

### Cited Findings
- Cesium (2026-04-27): streaming 3D Gaussian splats with hierarchical LOD in 3D Tiles — [Cesium](https://cesium.com/blog/2026/04/27/3d-gaussian-splats-lod/)
- World Labs Spark 2.0 (April 2026): web 3DGS renderer with automatic LoD and streaming — [Spark 2.0](https://worldlabs.ai/blog/spark-2.0)
- Research: LODGE (distant regions), CLoD-GS (popping-free continuous LOD), A LoD of Gaussians — [LODGE](https://arxiv.org/html/2505.23158v2), [A LoD of Gaussians](https://arxiv.org/html/2507.01110)
- Nanite voxels (section 1) is the shipped "voxel far proxy".

### Inferences
- For a procedurally generated, editable block world, splats would need regenerating on edits and are a poor fit: research-only for this project. Voxel/box proxies are the practical form of the same idea.

### Gaps
- Confirmed no shipped game examples (search found none, which is not proof there are none). Neural impostors, Lumen surface cache / distance fields as far representation: not researched.


---

# SECOND PASS (2026-11-30): fills for the thin sections

Source-reading key: [READ] = page or slide text actually fetched/extracted; [SNIPPET] = search-result summary only; [FORUM] = community claim.

## 9. GPU-driven pipeline numbers (priority 1)

### Takeaway
The measured evidence is strong and old: Ubisoft 2015 got a whole frame's geometry in 2.3 ms GPU / 0.2 ms CPU (one Jaguar core) on Xbox One; Frostbite 2016 culled 78% of triangles for 0.06-0.26 ms. Bevy 0.16 (2025) reports a 3x CPU-side gain at tens of thousands of objects. No source measures "10k-100k draws, MDI vs CPU loop" directly.

### Cited Findings
- Haar & Aaltonen, SIGGRAPH 2015 (Ubisoft, Assassin's Creed Unity), slides extracted locally from the PDF [READ]: 64 triangles per cluster; coarse frustum culling on CPU, then GPU culling of object+LOD and of clusters (frustum, occlusion, backface) with index-buffer compaction; occlusion depth from the 300 best occluders (about 600 us), downsampled to 512x256 (100 us), combined with last frame's reprojected depth (50 us), then a depth hierarchy. Benchmark on Xbox One, 1080p: object culling + LOD 0.28 ms (1st phase) / 0.26 ms (2nd phase); cluster culling 0.09 / 0.04 ms; G-buffer draw 1.60 ms / under 0.01 ms; pyramid 0.06 ms; total 2.3 ms; **CPU 0.2 ms on a single Jaguar core**. Torture test: 250,000 separate moving objects, 1 GB mesh data (10k+ meshes), 8k^2 texture cache atlas, DX11 path with only two DrawInstancedIndirect calls (no MDI). Virtual texturing (single texture binding, no batching by texture) is called the biggest difference to AC:Unity's renderer - [PDF](https://advances.realtimerendering.com/s2015/aaltonenhaar_siggraph2015_combined_final_footer_220dpi.pdf)
- Wihlidal, GDC 2016 (Frostbite, per-triangle compute culling) [READ, via SlideShare text]: no-tessellation scene at 1080p: 443,429 triangles, 78% culled (orientation 46% exclusive, depth 42%, small-primitive 30%, frustum 8%), 95,404 rendered; culling compute cost 0.26 ms XB1 / 0.15 ms PS4 / 0.06 ms PC (Fury X); frame time e.g. PC 0.79 ms to about 0.53 ms (async), PS4 4.56 to 3.89 ms; with tessellation PC 3.01 to 0.70 ms. The table text was garbled in extraction so sync/async labelling is uncertain - [SlideShare](https://www.slideshare.net/slideshow/optimizing-the-graphics-pipeline-with-compute-gdc-2016/59747720). Forum posters say the target hardware was GCN [FORUM] - [gamedev.net](https://gamedev.net/forums/topic/677240-per-triangle-culling-gdc-frostbite/5283150/)
- Bevy 0.16 release post (2025-04) [READ]: GPU-driven rendering about 3x faster than 0.15 on the heavy hotel section of a Caldera-derived scene: 10.16 ms vs 33.55 ms on a mobile RTX 4090, Vulkan, Linux; the figure includes all other optimisations between releases; "scenes with tens of thousands of objects": CPU rendering overhead drops by 3x or more. Needs GPU transform, multi-draw with GPU culling and bindless: full on Windows/Linux Vulkan; D3D12/OpenGL/WebGPU only get GPU transform; morph-target meshes and custom WGSL materials stay CPU-driven unless opted in. Occlusion culling (two-phase, experimental): no numbers, can be slower on small scenes, known precision issues (#14062). The 0.15-to-0.16 migration guide says Bevy began using multi-draw-indirect-count in preparation for two-phase occlusion culling [SNIPPET] - [Bevy 0.16](https://bevy.org/news/bevy-0-16/), [migration guide](https://bevy.org/learn/migration-guides/0-15-to-0-16/)
- Captain of Industry dev diary #56 (Unity) [READ]: product rendering from 32.3 ms to 1.7 ms (about 20x) on a 1M-product torture test via GPU instancing, persistent GPU pose buffer (8 bytes/instance, down from 20-64), one draw call per unique mesh - [Captain's Diary #56](https://coigame.com/Blog/cd-56)
- vkguide GPU-driven chapter: not fetched.

### Inferences
- A remaining CPU cost of about 0.2 ms per frame for a 250k-object scene (Ubisoft, 2015 console CPU) shows the floor: CPU only issues a handful of indirect calls and uploads changed instance data. For 10k-100k draws, the CPU cost with MDI + compute culling is therefore dominated by instance-data upload (changed objects only), not by draws; a CPU loop at that count costs milliseconds (Bevy's 3x figure is the only 2025 datapoint). No source gives per-draw CPU costs for wgpu; wgpu's per-command validation overhead on the CPU makes the "few big indirect calls" shape even more important (inference, not measured).
- Two-phase occlusion culling is optional: Bevy ships it experimental and warns it can lose on small scenes. For boxes on a sphere with mostly open sky, frustum + distance/size culling gets most of the win.

### Gaps
- No source gives MDI vs CPU-loop CPU microseconds per draw. vkguide chapter not read. Alan Wake 2 and Activision GPU-driven numbers still not retrieved.

## 10. Factories and crowds (priority 2)

### Takeaway
Real shipping answers are: persistent GPU instance buffers with tiny per-instance records, a unified renderer with texture arrays, fused/merged LODs at distance, per-segment LOD for belts and reduced update rate for far belts, and not drawing items beyond a range. Dyson Sphere Program has no official rendering write-up that I could find.

### Cited Findings
- Captain of Industry (Unity) [READ]: 8-byte instances, one draw per unique mesh, up to 3 LODs per product but only worth it if each LOD has enough instances to justify its draw calls; "stack LOD" fuses three stacked products into one mesh at distance; several copies of a tiny mesh baked into one mesh per instance; long conveyors use per-segment LODs and distant conveyors update less often; under 50 triangles per product; items beyond render distance not drawn; reserve stream visibility check under 0.1 ms; 1M-product test 23 to 78 fps, total frame 43.4 to 12.8 ms (11.1 ms with no products) - [Captain's Diary #56](https://coigame.com/Blog/cd-56)
- Satisfactory (modding docs, Update 4 system, replaced in Update 5) [READ]: each belt writes position/orientation into a global texture; items are told roughly where along the belt they sit; the Factory_Baked shader computes a World Position Offset from that, so belt motion costs no CPU; materials split into LOD1 (with rotation) and LOD2 (no rotation) for far items; built because of UE 4.25.3 instancing changes; a developer writeup lists known issues: visibility flicker at LOD switches and stutter from bucket generation [SNIPPET] - [ficsit docs](https://docs.ficsit.app/satisfactory-modding/v3.3.2/Development/Satisfactory/ConveyorRendering.html). A forum reply says items pressed together are tracked as groups [FORUM].
- Dyson Sphere Program: no official rendering blog found. Official patch notes [SNIPPET]: sphere overhead from about 95-100 ms to 43-46 ms per non-critical frame; belts, sorters and cargo rendering logic moved to dynamic allocation in a multithreading framework (logic 22 ms to 11.7 ms on one save). Mod SphereOpt v0.8.0 [SNIPPET]: instanced shell hexagons, one draw per layer, LOD + frustum culling for frames/nodes, 55 to 85 fps on a giant sphere (pass 1's "18 to 85" figure came from the mod's Thunderstore page; the two describe different benchmark states) - [SphereOpt GitHub](https://github.com/andyoneal/SphereOpt), [dev tracker](https://www.developertracker.com/dyson-sphere-program/). A Bilibili post says DSP plays pre-baked building animations with GPU instancing [unverified, not opened].
- Factorio Friday Facts [SNIPPET only, posts not opened]: batching needs sprites in an atlas, otherwise thousands of draw calls; zoomed-out views are a texture-sampling problem (a 256 px entity shrunk to 32 px samples every eighth source pixel); FFF #251 says a point-sprite idea was shelved as CPU rendering was fast enough - [FFF #264](https://factorio.com/blog/post/fff-264), [FFF #251](https://factorio.com/blog/post/fff-251), [FFF #227](https://www.factorio.com/blog/post/fff-227)
- Vertex-animation textures / instanced crowds: GPU Gems 3 ch. 2 (2007) stores bone matrices per frame in a texture; Unity's animation-instancing sizing: 50 bones x 30 keyframes = 6000 texels, about 174 animations in a 1024^2 texture; an 80.lv case reports 6,000 VAT characters (no fps stated); a UE forum report says an AnimToTexture-style setup hit a GPU limit after a few hundred characters, suspected cost in both shadow and base passes [FORUM] - [GPU Gems 3](https://developer.nvidia.com/gpugems/GPUGems3/gpugems3_ch02.html), [Unity blog](https://blog.unity.com/engine-platform/animation-instancing-for-skinnedmeshrenderer), [80.lv](https://80.lv/articles/6-000-agents-on-one-game-thread-novel-high-performance-framework-for-gpu-driven-crowd-systems/), [UE forum](https://forums.unrealengine.com/t/animtotexute-is-putting-pressure-on-basepass-and-shadowdepths/1145774)
- Nanite skinning stops animating below a screen-size threshold (section 1).

### Inferences
- Beyond the detail range the pattern is: fewer, fused instances (stack/merge LOD), then a baked single mesh per segment, then not drawn. For belts in a box game, a belt can be one instanced strip with items positioned in the shader from a (segment, offset) pair, like Satisfactory/CoI; an item costs one 8-byte record.
- Box models animated by per-part transforms (not skinning) are cheaper than VAT: animation = per-instance clock + state, parts transformed in the vertex shader from a small table; shadow passes pay the same cost (the UE forum warning).
- Simulation/representation split: render from a snapshot buffer that sim writes by delta, as CoI's persistent buffer does.

### Gaps
- No official DSP rendering numbers. FFF posts not opened. Satisfactory's current (post-Update 5, UE5) belt renderer undocumented in what I found.

## 11. Shadows and lights at distance (priority 3)

### Takeaway
Epic's VSM experience: caching breaks with a moving sun and animated foliage; Fortnite dropped directional-light caching and relied on cheap raw rendering via Nanite. Clustered light culling has solid (2012) numbers. Far-field height-field/distance-field shadows were not found with numbers.

### Cited Findings
- Fortnite VSM tech blog (via search snippet; the page returned 403) [SNIPPET]: caching hurt by animated trees and a continuously moving sun; they dropped directional-light shadow caching; throttling updates gives artefacts near the camera; reprojecting cache eats savings; Nanite conversion was the first step since non-Nanite geometry overlapping many pages is costly - [Fortnite VSM blog](https://www.unrealengine.com/tech-blog/virtual-shadow-maps-in-fortnite-battle-royale-chapter-4)
- UE docs [SNIPPET]: VSM virtual resolution 16k x 16k, clipmaps increase directional-light resolution; 5.4 added separate static caching (community post) - [UE docs](https://dev.epicgames.com/documentation/unreal-engine/virtual-shadow-maps-in-unreal-engine)
- Nanite foliage doc: VSM needs animation disabled at distance (section 1).
- Haar 2015 [READ]: GPU-culled virtual shadow map (128k^2 virtual, 256^2-texel pages, needed pages found from the z-buffer) - [PDF](https://advances.realtimerendering.com/s2015/aaltonenhaar_siggraph2015_combined_final_footer_220dpi.pdf)
- Clustered shading (Olsson, Billeter, Assarsson, HPG 2012) [SNIPPET]: up to about a million lights; in their test clustered about 17 ms (clustering 2.3, assignment 1.5, shading 5.6) vs tiled about 26 ms (2012 hardware); DOOM 2016 used a 16x9x24 cluster grid (community note) - [Chalmers](https://research.chalmers.se/en/publication/161725)
- Teardown (Wittens frame teardown) [SNIPPET]: voxel volume textures per object, G-buffer of 5 targets; area-light shadows traced; no far-shadow detail retrieved - [acko.net](https://acko.net/blog/teardown-frame-teardown/)

### Inferences
- With a slowly moving sun, a cascaded map whose far cascades update on a schedule (round-robin) is plausible, but Epic reports artefacts from skipping updates near the camera; keep the near cascade every frame and throttle only far ones. Far shadows could come from the block heightfield (ray-march a coarse height/occupancy mip) since that data already exists; no source verified this.
- Far block lights: cull by clusters, then draw beyond range as additive sprites (inference; not in sources).

### Gaps
- No ms cost for VSM; no source for contact shadows or height-field far shadows.

## 12. Shimmer and AA for a blocky look (priority 4)

### Takeaway
For block atlases the main distance problem is mip colour bleeding between tiles; fixes are per-tile mips, padding, a capped mip level, or a texture array. Developers report MSAA seams with big atlases; Teardown uses blue-noise discard + TAA. Toksvig/Kaplanyan matter only for specular/normal-mapped surfaces.

### Cited Findings
- Lysenko (0fps, 2013) [SNIPPET]: glGenerateMipmaps blurs across atlas tile boundaries, giving seams at range; fix with per-tile mipmaps; mip storage up to 2x memory - [0fps](https://0fps.net/2013/07/09/texture-atlases-wrapping-and-mip-mapping)
- Khronos forum: cap the max mip level so tiles never shrink below one texel; padding is the traditional fix; one indie dev says switching to Texture2DArray removed mip artefacts [FORUM] - [Khronos](https://community.khronos.org/t/texture-atlas-bleeding-issue-on-3d-sprites-w-gl-nearest/105414)
- A Godot voxel issue reports 8x MSAA creating seams between blocks (worse with bigger atlas), FXAA not [FORUM, unverified] - [godot_voxel #510](https://github.com/Zylann/godot_voxel/issues/510)
- Teardown renders opaque with discard against blue noise, resolved by TAA [SNIPPET] - [teardown breakdown](https://juandiegomontoya.github.io/teardown_breakdown.html)
- Kaplanyan, Hill, Patney, Lefohn, "Filtering Distributions of Normals for Shading Antialiasing", HPG 2016 (best paper) [SNIPPET: abstract only]: estimates a filter region in half-vector slope space and filters the NDF; GPU friendly, temporally stable, works with deferred shading and normal-map filtering - [NVIDIA](https://research.nvidia.com/publication/2016-06_filtering-distributions-normals-shading-antialiasing)
- Toksvig, minimum-size clamp, coverage fading: no source retrieved.

### Inferences
- A texture array (one layer per block texture) with its own mip chain gives correct per-tile mips without padding; keep nearest magnification in-tile for the pixel-art look but use mips + anisotropic at minification (judgement). With mostly diffuse blocks, Toksvig-type work is unnecessary unless shiny/normal-mapped materials appear.
- Thin sub-pixel features (grass, wires, plant cards) are what shimmer; coverage fade or minimum pixel width (as Ghost of Tsushima widens blades) is the fix; no measured source.

### Gaps
- No voxel-engine developer survey of TAA vs MSAA vs SMAA; alpha-to-coverage not covered; anisotropy numbers not found.

## 13. Trees and vegetation far away (priority 5)

### Takeaway
Fortnite's distant foliage impostors use 12x12 frames at 2048 texture; the pixel shader is costlier than a billboard because it blends the three nearest frames. The Horizon talk found covers placement, not far LOD. Ghost of Tsushima far foliage is known only from fan summaries.

### Cited Findings
- Epic impostor baker docs [SNIPPET]: Fortnite distant foliage uses a 12x12 frame distribution and a 2048 texture; impostors have fewer vertices than billboards but a costlier pixel shader; Brucks' original baker used a 3x3 layout (8 sides + top) with visible seams [80.lv snippet]; a larger atlas gives smoother frame transitions at higher cost (Unity docs) - [Epic](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine), [80.lv](https://80.lv/articles/impostor-baker-for-ue4/), [Unity docs](https://docs.unity3d.com/Packages/com.unity.industry.toolkit@3.1/manual/Actions/Autogenerated/BakeImpostor.html). Brucks' own post (shaderbits.com, 2018) not retrieved.
- Horizon Zero Dawn (GDC 2017, van Muijden) [SNIPPET]: GPU placement: 500+ asset types, 100,000+ objects in scene, about 250 us average GPU busy time; world data is 2D maps streamed in sections, deterministic and locally stable - [Guerrilla slides](https://www.guerrilla-games.com/media/News/Files/GDC2017_VanMuijden_GPUBasedProceduralPlacementInHorizonZeroDawn.pdf). Far-tree LOD and Forbidden West: not found.
- Ghost of Tsushima [FORUM/secondary only; slides not reached]: grass blades 15 vs 7 vertices, vertex-shifted blend to avoid pop, fewer wider blades at distance, far foliage replaced by an artist-authored texture; Sucker Punch's blog says tree/bush wind used two layers of procedural gusts - [PlayStation Blog](https://blog.playstation.com/?p=333111), [GDC Vault listing](https://gdcvault.com/play/1027214/contactUs)
- Blocky/voxel games' far trees: nothing found.

### Inferences
- A blocky tree has so few distinct looks that a 12x12 impostor atlas is overkill; a baked low-resolution colour blob per tree with fog fade is probably the cheapest far form (inference).

### Gaps
- Brucks' post, Horizon far LOD, Ghost of Tsushima primary slides, voxel-game far trees.

## 14. Perception and thresholds (priority 6)

### Takeaway
No game-specific study found. Literature says popping depends on how abruptly detail appears and on attention; eyes are more sensitive to intensity changes than geometry changes; popping is weakly perceived during saccades. The only numeric threshold found is again about 1 pixel.

### Cited Findings
- 1981 US Navy report (NAVTRAEQUIPCEN 81-C-0105-8) [SNIPPET]: popping depends on how steeply detail appears/disappears over time; attention affects sensitivity - [DTIC](https://apps.dtic.mil/sti/pdfs/ADA136769.pdf)
- Watson et al. peripheral LOD experiments (date unclear) [SNIPPET]: above a task-dependent perceptibility level, detail contrast predicts perceptibility better than detail size - [arXiv listing](https://arxiv.org/abs/2506.22583v1)
- 2022 gaze-contingent streaming paper [SNIPPET]: popping perceived by spatial frequency and retinal velocity; weak popping perceived during saccades - [arXiv 2201.03484](https://arxiv.org/pdf/2201.03484)
- LOD lectures [SNIPPET]: two thresholds per switch (hysteresis); Lindstrom et al. compare 1 px and 4 px error thresholds; Hoppe's geomorphs smooth progressive-mesh transitions - [Lindstrom 96](https://www.cs.princeton.edu/courses/archive/spr01/cs598b/papers/lindstrom96.pdf), [Hoppe 97](https://www.cs.princeton.edu/courses/archive/spr01/cs598b/papers/hoppe97.pdf)
- An older patent [SNIPPET]: the eye forgives gradual geometric change but is extremely sensitive to intensity variations (argument, not an experiment).
- Unreal/Unity default LOD screen sizes and CDLOD morph ranges: not found.

### Inferences
- Popping that changes average colour/brightness (a tree turning into a lighter impostor) is likelier to be noticed than a shape change, so match the proxy's mean colour and lighting and fade over many frames.

### Gaps
- No player-facing ranking of popping vs low detail vs shimmer; no default-threshold table; CDLOD.

## 15. wgpu confirmations (priority 7)

### Cited Findings
- docs.rs wgpu 30.0.2 Features page [READ, first 100k of 148k chars]: has `MULTI_DRAW_INDIRECT_COUNT`, native only; no `MULTI_DRAW_INDIRECT` entry in the part read. The page says that with the count feature present, `multi_draw_indirect` calls are not emulated with a series of `draw_indirect` calls, implying a fallback loop without it - [wgpu Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)
- Release in which MULTI_DRAW_INDIRECT stopped being a feature flag: not confirmed (a pyup changelog snippet only shows Metal support being added in PR 2737, so it was once a feature) - [pyup snippet](https://pyup.io/packages/pypi/wgpu/changelog?page=5)
- FSR 1/2 ports to WGSL/wgpu: search found none. Absence of results is weak evidence - [search only]
- Chrome's WebGPU multi-draw-indirect remains non-standard/experimental (Nov 2025 post) [SNIPPET] - [Dawn docs](https://dawn.googlesource.com/dawn.git/+/chromium/7037/docs/dawn/features/multi_draw_indirect.md)

### Inferences
- Always call the multi_draw APIs (emulated if needed) and check `MULTI_DRAW_INDIRECT_COUNT` for the GPU-count variant; on an RTX 3070 on Vulkan/DX12 it is present.

### Gaps
- Exact release where MULTI_DRAW_INDIRECT became core; any FSR port.

---

# UPDATED GAPS LIST (supersedes per-section gaps above where they overlap)

Still not answered after both passes:
- Direct measurement of CPU cost per frame for 10k-100k draws with MDI + compute culling vs a CPU loop; vkguide chapter; Alan Wake 2 / Activision GPU-driven numbers.
- Official Dyson Sphere Program rendering write-up; Factorio FFF posts opened in full; Satisfactory's current UE5 belt renderer.
- Virtual shadow map ms cost; far-shadow methods (height-field/distance-field) and contact shadows with numbers; far-light sprite practice.
- Toksvig/min-size/coverage-fade sources; TAA vs MSAA vs SMAA reports from voxel developers; anisotropy numbers.
- Brucks' impostor post (atlas sizes); Horizon far-tree LOD; Ghost of Tsushima primary slides; far-tree practice in voxel games.
- Perception: no game-player study; no default LOD screen-size table; CDLOD.
- wgpu: release where MULTI_DRAW_INDIRECT became core; any open FSR 1/2 port.
- From pass 1, still open: Scthe/LVSTRI blogs, Nanite 5.4-5.7 numbers, Karis 2021 primary slides, Lumen/distance-field far representation. (Unity, Godot, neural impostors and VRS skipped by instruction.)
