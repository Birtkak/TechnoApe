# Drawing many bodies: impostors, LOD chains and far points for up to 1024 fragments

Scope: separate bodies (fragments 10 m to 4 km across, up to 1024) in the wgpu engine. Terrain LOD inside one body, atmosphere, the existing point-of-light rule and the general instance pipeline are covered by `reports/Distant rendering and LOD options.md` and are not repeated. The engine context below (256 fixed slots, ADR 0356; traced sun shadows; camera-relative f32 with reversed infinite Z) comes from the task brief and that report. Research was capped at about 20 tool calls; several primary pages (Brucks's blog, the Kopernicus wiki, Quilez's sphere-shadow page, the SpaceEngine thesis PDF) could not be fetched, so some findings rest on secondary pages or search snippets. These are marked.

## Impostors: octahedral, ray-traced sphere, relief; sun lighting; runtime baking

### Takeaway
Octahedral impostors (Fortnite / UE ImpostorBaker) bake material data, not lighting, so they can be lit by a moving sun from normal and depth maps. But their atlas (about 2048 px per object) costs too much memory to give one to each of 1024 unique fragments. The cheap fit for rocky bodies that are roughly round is a **ray-traced sphere impostor**: a screen-bounding quad whose fragment shader intersects a sphere, or ray-marches a small per-body radius cubemap ("relief sphere"), and writes true depth. That gives correct silhouettes, sun lighting and shadows from about 100 KB per body.

### Cited Findings
- UE ImpostorBaker offers three modes: Full Sphere (all directions), Upper Hemisphere (views from above only) and Traditional Billboards (nine views in 3 x 3, one card each) — [Epic ImpostorBaker docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine)
- FramesXY = 16 gives 256 sub-frames; Fortnite uses XY = 12 (144 frames) for distant foliage; Epic uses a final texture resolution of 2048; capture resolution defaults to 512 and should be at least 2x the sub-frame size (supersampling) — [Epic ImpostorBaker docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine)
- The baker captures material channels (BaseColor and Normal by default, plus packed Specular/Roughness/Opacity/Depth etc.); lighting is not baked, it is computed at runtime; the preview lets you rotate the sun to check — [Epic ImpostorBaker docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine)
- At runtime the material blends the three nearest captured frames on one sprite; an impostor card is 8 triangles / 9 vertices against 72 triangles / 81 vertices for 8 billboard cards; impostors are generally faster than billboards but have a dearer pixel shader; parallax modes cost: none < single sample < iterative ("iterative can closely match the source mesh") — [Epic ImpostorBaker docs](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine)
- Octahedral / hemi-octahedral layouts are used because they give a fairly uniform spread of view directions and are cheap to compute in a shader — [arycama, Imposter Baking and Rendering](https://arycama.github.io/2024/10/05/Imposters.html); origin in Ryan Brucks's 2018 Fortnite post, known only via citing pages (search snippet) — [Octahedral imposters write-up](https://smailikhappy.github.io/posts/Octahedral_imposters/)
- A runtime implementation: orthographic capture sized to the object's bounding sphere; captures albedo, normals and depth; a texture array is preferred over an atlas to avoid border and mip bleeding (example 12 x 12 frames of 128 x 128); three-frame blending by barycentric weight on the octahedral triangle; parallax by depth; pixel depth offset (writing custom depth) so shadows, SSAO and contact shadows act on the impostor; proxy mesh a low-vertex convex hull or the AABB — [arycama](https://arycama.github.io/2024/10/05/Imposters.html)
- Libraries that bake depth + normal + PBR + albedo/alpha say this lets the impostor be fully relit and depth-composited; popping comes from too few view angles or poor blending (forum, search summary) — [three.js forum: forest of octahedral impostors](https://discourse.threejs.org/t/a-forest-of-octahedral-impostors/85735); [meep-engine octahedral README](https://unpkg.com/@woosh/meep-engine@2.124.2/src/engine/graphics/impostors/octahedral/README.md)
- Sampling the 2 x 2 tile group around the view direction and blending bilinearly removes the frame snap (devlog, search snippet) — [Cinevva devlog part 19](https://app.cinevva.com/blog/2026-05-04-open-world-browser-part-19-imposters)
- Ray-traced sphere impostors: a flat billboard only gives the depth buffer a circle, so the fragment shader must find the true sphere hit, project it and write its depth (gl_FragDepth / WGSL `@builtin(frag_depth)`) — [Deceit in Depth, gltut](https://paroj.github.io/gltut/Illumination/Tut13%20Deceit%20in%20Depth.html); [Lies and Impostors](https://paroj.github.io/gltut/Illumination/Tutorial%2013.html)
- Size the quad tightly to the sphere's projected footprint to cut overdraw, clamp tangent points behind the camera to the screen edge, place the quad on the sphere's front plane, use flat interpolation for per-sphere attributes (search snippet) — [suckless-ogl billboard optimization](https://yoyonel.github.io/suckless-ogl/billboard_optimization); the rigorous bound is Mara, McGuire and Luebke 2013, "2D Polyhedral Bounds of a Clipped, Perspective-Projected 3D Sphere" (JCGT; not read)
- Writing frag depth and using discard disable early-Z; conservative-depth declarations can keep some hierarchical-Z (search snippet) — [rerun PR 6508](https://github.com/rerun-io/rerun/pull/6508)
- Relief / displacement on impostor surfaces: GPU Gems 3 ch. 21 is the classic per-pixel displacement reference (search result only, not read) — [GPU Gems 3 ch. 21](https://developer.nvidia.com/gpugems/GPUGems3/gpugems3_ch21.html)

### Inferences
- **Octahedral memory does not scale to 1024 unique bodies.** 12 x 12 frames of 128 px is 1536 x 1536 per map; with albedo and normal+depth as two RGBA8 maps that is about 18.9 MB per body uncompressed, about 19 GB for 1024 (arithmetic, not sourced). Even 8 x 8 frames of 32 px (256 x 256, about 0.5 MB per body) is about 0.5 GB for 1024. Octahedral impostors fit only a few nearest mid-range bodies, or many copies of a few shapes, which broken fragments are not.
- **Relief sphere impostor (recommended mid/far form):** per body, a tiny cube map of surface radius plus albedo (e.g. 6 x 32 x 32 texels, R16 radius + RGBA8 colour, about 37 KB; 6 x 64 x 64 is about 150 KB; 1024 bodies = 37 to 150 MB). The fragment shader ray-marches the radius field inside the bounding sphere (a few to ~16 steps), takes the normal from the radius gradient, lights it with the same sun BRDF as terrain and writes true depth. It is view-independent, so one bake serves every angle (unlike octahedral frames), and the depth it writes makes it a valid shadow receiver and depth-composited with near meshes.
- **Baking it at runtime for a fresh fragment:** the fragment's voxels already exist on the CPU/GPU, so the bake is a per-texel ray from the centre outward (or a max over voxel columns) into a cubemap, a compute dispatch of 6 x N x N threads per body; it can run on a worker or a GPU queue, in a frame or two, and be refreshed when the fragment is edited. No source measures this; the voxel-to-radius step only works for star-shaped fragments (every surface point visible from the centre). Strongly concave or hollow fragments would need an octahedral depth bake, or a convex-hull proxy mesh.
- Lighting consistency: bake **only** albedo and geometry (radius / normal / depth), never lighting, as Epic does; apply the sun, the eclipse term (below) and the atmosphere term at runtime with the same functions as terrain, or the hand-over will show.
- With no TAA in the engine, a dithered hand-over between mesh and impostor will grain; a depth-correct impostor allows a short hard switch at a screen-size threshold where the two silhouettes differ by under about a pixel.

### Gaps
- Brucks's original octahedral post could not be fetched (the page returned only tags); its exact numbers are known only through Epic's docs.
- No measured GPU cost per pixel for octahedral against ray-marched sphere impostors was found.
- No source describes runtime impostor baking for procedurally broken or voxel objects.

## LOD chain per body: forms, screen-size thresholds, hysteresis; how space games do it

### Takeaway
Every source that names a mechanism uses the same ladder: full mesh, then fewer-triangle LODs chosen on the GPU by screen size, then a cheap far form (a scaled sphere or impostor), then a point. Hysteresis and a short hand-over hide each switch. For fragments here, a four-rung ladder keyed to projected diameter in pixels fits: voxel chunk mesh (full quadtree) → coarse single-level shell → relief sphere impostor → point. Thresholds can be fixed by the rule "switch when the two forms differ by under 1 px".

### Cited Findings
- NVIDIA's Asteroids demo: each asteroid has 10 LOD levels, the top one up to 6 million triangles; a task shader tests visibility per asteroid and selects the LOD, mesh shaders cull meshlets, and hardware culls triangles. It starts from "trillions" of potentially visible triangles and cuts that by several orders of magnitude. No frame timings or asteroid count are given — [NVIDIA blog, Turing mesh shaders Asteroids demo](https://developer.nvidia.com/blog/using-turing-mesh-shaders-nvidia-asteroids-demo/)
- SpaceEngine: a master's internship report (Université de Montréal) describes implementing rendering of "millions of instantiated objects" (asteroid fields) for SpaceEngine in Vulkan with GPU culling and LOD, reaching 60 fps (search summaries only; the PDF exceeded the fetch limit) — [Dias, internship thesis](https://alexmdias.github.io/assets/thesis.pdf)
- A Unity developer reported about 3,000 asteroid bodies at a steady 30 fps on one PC before performance dropped, and worked around it by recycling a small set of bodies near the player (search summary) — [ModDB: asteroids asteroids everywhere](https://www.moddb.com/features/asteroids-asteroids-everywhere)
- A three.js project draws 100,000 procedural rocks (SDF polygonised with marching cubes) and drops noise-based shading for distant rocks (search summary) — [100K procedural rocks](https://discourse.threejs.org/t/100k-procedural-rocks-brutally-optimized/89578)
- Kerbal Space Program: "ScaledSpace" is the separate low-detail globe used at range, and PQS (near terrain) and ScaledSpace shapes mismatching on the Mun and Minmus is a reported modder problem (forum, search summary) — [KSP forum search result](https://forum.kerbalspaceprogram.com/topic/156989-kopernicus-pqs-planetmoon-problemsdisappears); ScaledVersion fade settings exist in Kopernicus (prior report) — [Kopernicus wiki](https://kopernicuswiki.github.io/wiki/main/ScaledVersion.html) (404 on this fetch)
- Elite Dangerous: Stellar Forge generates bodies and both stellar and planetary asteroid rings deterministically from a galaxy model; no rendering detail on asteroid instancing was found (forum and press, search summaries) — [80.lv: generating the universe in Elite Dangerous](https://80.lv/articles/generating-the-universe-in-elite-dangerous/); [PC Gamer on Elite planets](https://www.pcgamer.com/the-mind-bending-science-behind-the-planets-of-elite-dangerous/)
- Star Citizen: a StarEngine demo lists "real-time large scale asteroid belt generation and rendering", with no implementation detail (search snippet) — [overclock3d](https://overclock3d.net/?p=265778)
- Prior report: switch LODs when the difference is under one pixel ([zeux.io](https://zeux.io/2025/09/30/billions-of-triangles-in-minutes/)); hysteresis is standard LOD practice ([Lindstrom 96](https://www.cs.princeton.edu/courses/archive/spr01/cs598b/papers/lindstrom96.pdf)); sub-pixel bodies should carry brightness by solid angle ([Schneegans et al. 2025](https://diglib.eg.org/items/fc13d662-0f6a-4a23-9ae2-d7f1ec1afc78/full))

### Inferences
- Suggested ladder with projected diameter `D` in pixels (D = 2·atan(r/d)/fov_y × screen_h). Thresholds are a starting point to tune, not sourced:
  1. **Full voxel body** (its own chunk quadtree, traced shadows): D > ~400 px, or the camera within a few radii. Counts against the GPU-resident chunk slots.
  2. **Coarse shell**: one coarse level of the body's own chunks (the quadtree stopped at one root level), or a cube-sphere grid of 6 x 16 x 16 quads displaced by the radius cubemap. Roughly 100 to 400 px. Kept as a real mesh so it still has a BLAS and casts traced shadows.
  3. **Relief sphere impostor** (above): ~3 to 100 px. No BLAS; shadows from it use the analytic sphere term (next sections).
  4. **Point**: below ~1.5 to 4 px, the existing point-of-light rule, brightness from solid angle × albedo × phase.
- Hysteresis: switch up at D and down at about 0.8·D, and switch at most one rung per frame per body; keep the old form drawn until the new one's resources (mesh, BLAS, cubemap) are resident, so a fragment never vanishes for a frame.
- A 10 m fragment is 1.5 px across at roughly 6 km with a 70° vertical field of view at 1440p (arithmetic). So most of the 1024 small fragments will sit in rungs 3 and 4 most of the time, and only a handful will need rung 1. This is why a fixed 256-slot cap mostly matters for rungs 1 and 2.
- KSP's lesson for the hand-over: the far form must be generated from the same data as the near form (here the radius cubemap from the voxels), or shapes disagree in the swap band.

### Gaps
- No primary source for SpaceEngine's, Elite's, Star Citizen's or Universe Sandbox's actual LOD thresholds or counts was found; Universe Sandbox was not searched for, for lack of budget.
- Stock KSP scaled-space scale factor and fade altitudes were not confirmed (the Kopernicus wiki returned 404).

## GPU-driven rendering in wgpu 30: one buffer of 1024 bodies, compute culling, indirect draws

### Takeaway
wgpu 30 supports this directly on the engine's Vulkan path. `multi_draw_indirect` exists on the render pass, and with the `MULTI_DRAW_INDIRECT_COUNT` feature (Vulkan 1.2+, DX12) it runs natively with a GPU-written count rather than being emulated. One storage buffer holding all 1024 bodies, plus a compute pass that culls, picks a rung and appends draws, costs microseconds at this count. So the 256-slot cap need only bound **full-mesh** bodies, never impostor and point bodies.

### Cited Findings
- wgpu 30.0.2: `MULTI_DRAW_INDIRECT_COUNT` "allows the user to call `RenderPass::multi_draw_indirect_count` and `multi_draw_indexed_indirect_count`"; with it present, the non-count `multi_draw_indirect` calls "are not being emulated with a series of `draw_indirect` calls"; supported natively on DX12 and Vulkan 1.2+ (or VK_KHR_draw_indirect_count) — [wgpu 30 Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)
- `INDIRECT_FIRST_INSTANCE` allows a non-zero `first_instance` in indirect draws (without it the value may be ignored); supported on Vulkan, DX12, Metal and WebGPU, not GLES/WebGL — [wgpu 30 Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)
- In wgpu 26, multi-draw-indirect was listed as native on DX12/Vulkan and emulated on Metal, OpenGL and WebGPU — [wgpu-types 26 FeaturesWGPU](https://docs.rs/wgpu-types/26.0.0/wgpu_types/struct.FeaturesWGPU.html)
- GPU-driven pipeline at scale: 2.3 ms GPU and 0.2 ms CPU on one console core, 250,000-object stress test — [Haar and Aaltonen, SIGGRAPH 2015](https://advances.realtimerendering.com/s2015/aaltonenhaar_siggraph2015_combined_final_footer_220dpi.pdf) (via prior report)
- Wihlidal's GDC 2016 "Optimizing the Graphics Pipeline with Compute" covers compute culling of clusters (cone test) and triangles before the rasteriser (slides 41 to 44 per a forum thread; the slides themselves were not read) — [gamedev.net thread](https://gamedev.net/forums/topic/677240-per-triangle-culling-gdc-frostbite/5283687/)
- The engine already draws terrain with multi-draw indirect from one big quad buffer (prior report) — `reports/Distant rendering and LOD options.md`

### Inferences
- **Layout:** one `BodyGpu` record per body (f32 camera-relative centre written each frame from f64, radius, rotation quaternion, rung, cubemap layer index, albedo, flags: about 64 B; 1024 × 64 B = 64 KB uploaded per frame, trivial). Body orbits are already simulated on the CPU, so the frame thread only packs and uploads; no per-body draw call.
- **Cull pass:** one compute dispatch of 1024 threads: frustum test of the bounding sphere, a horizon test against the nearest large body (is the fragment behind Terra?), projected size → rung (with hysteresis state stored in the buffer), then an atomic append into per-rung instance lists and indirect args. Point and impostor rungs become **one instanced draw each** (`draw_indirect` with the instance count written by the GPU). Full and coarse rungs stay in the existing chunk path, which already uses multi-draw indirect.
- The 256-slot decision (ADR 0356) then reads as a residency budget for rung-1/2 bodies (their chunk meshes and BLASes), chosen nearest-first or largest-D-first, while all 1024 bodies are always drawn in some form. No extra cap on draws is needed below rung 2.
- Impostor bodies need a texture-array layer each (cubemap array of 1024 layers at 32² is small). A bind-less texture array is not required.
- The traced-shadow path needs geometry in the TLAS; impostor-rung bodies would not be in it, so their shadows must come from the analytic term below. That is a design choice to record, not a limitation of wgpu.

### Gaps
- No source measures wgpu's own per-dispatch or per-indirect-draw CPU overhead; the cost at 1024 bodies is estimated, not measured.
- Whether `RenderPass::multi_draw_indirect` itself still needs a feature flag in wgpu 30 was not settled: the page fetched lists only the COUNT variant. This needs checking against the wgpu 30 CHANGELOG.

## Shadows and eclipses between many bodies, cheaply

### Takeaway
With a single sun, the shadow one round body casts on another can be computed analytically per pixel. Take the fraction of the sun's disc covered by the occluder's disc as seen from the shaded point: a circle-circle overlap gives an exact penumbra and umbra, and Quilez's sphere soft shadow is the cheap smoothstep version. Each term costs a handful of ALU per occluder. A per-body list of potential occluders, built in the same culling compute pass, keeps the loop to a few occluders per pixel.

### Cited Findings
- Quilez's analytic sphere soft shadow: darkness depends on the closest distance d from the shadow ray to the sphere and how far along the ray (t) that occurs; the penumbra scales with d/t, shaped by smoothstep and a sharpness k. Closed form, no sampling, noise-free and stable (search snippet; the page itself 404'd on fetch) — [Quilez, sphere shadow](https://iquilezles.org/articles/sphereshadow); the function is also listed among his sphere functions (smoothstep of k·d/t) — [Quilez, sphere functions](https://iquilezles.org/articles/spherefunctions/)
- Quilez's analytic sphere ambient occlusion: occlusion depends only on r/d; the final expression costs an inversesqrt, a dot product and a few multiplies per fragment, and it stays fully dynamic as the sphere moves — [Quilez, sphere AO](https://iquilezles.org/articles/sphereao)
- Penumbra width should start at zero at the occluder and grow linearly with distance from it (inexpensive ray-traced soft shadow paper, search snippet) — [core.ac.uk PDF](https://core.ac.uk/download/276282529.pdf)
- Ray-marched soft shadows estimate the penumbra as h/t along the march — [Quilez, rmshadows](https://iquilezles.org/articles/rmshadows)

### Inferences
- **Physically right eclipse term (better than k-smoothstep for this game's sun):** from the shaded point P, the sun is a disc of angular radius αs = asin(Rsun/|S−P|), the occluder a disc of angular radius αo = asin(r/|C−P|), with angular separation θ between their centres. Visible sun fraction = 1 − overlap(αs, αo, θ)/(π αs²), using the standard circle-intersection area. That gives umbra, penumbra and annular eclipses for free (for example Luna transiting Terra's sun), with sizes set by real masses and distances, as the "real astrophysics" rule asks. Cost is roughly 2 asin/acos and ~20 ALU per occluder; the cheap form replaces acos with a smoothstep on (θ − |αs−αo|)/(2·min(αs,αo)).
- **Where it applies:** to every receiver (voxel terrain, coarse shells, impostors) for occluders that are in impostor or point rungs, and for large bodies (Terra on a fragment, a fragment on Terra) at distances where traced shadows have no geometry. Near bodies in rung 1 keep traced shadows; to avoid double-counting, an occluder is analytic only if it is not in the TLAS.
- **Occluder list:** in the cull pass, for each body B, test each other body O against the shadow cylinder or cone from B towards the sun (a dot product and a distance; 1024² = 1M tests, about 1 ms of GPU at worst; restrict it to the visible bodies or to bodies with a non-trivial angular size from B to cut it far down). Write up to 4 to 8 occluders per body; the fragment shader loops over its body's list. With bodies orbiting, the list changes slowly and could also be built on the CPU at a few Hz from the n-body state.
- Fragments are not spheres; using the bounding sphere overestimates the shadow. An equivalent-area radius (or the cubemap's mean radius) is a better default; the error sits only in the penumbra shape at range, where it is invisible.
- Sphere AO (Quilez) could darken fragments close to each other (a cluster of rubble) at a few ALU per pair; it is optional.

### Gaps
- Quilez's sphere-shadow page could not be fetched, so his exact function is quoted only from snippets.
- No game source describes eclipse shading between many bodies; the circle-overlap method is standard geometry, not a cited game practice.

## Precision: camera-relative / floating origin rendering, reversed-Z

### Takeaway
The engine's existing scheme (f64 on the CPU, camera-relative f32 on the GPU, reversed infinite Z with a float depth buffer) already covers bodies kilometres to hundreds of kilometres away. The only new rules for many bodies are to subtract the camera in f64 before converting each body's centre, and to write impostor depth through the same reversed projection.

### Cited Findings
- Reversed depth with a floating-point depth buffer and camera-relative positions is the accepted baseline for large ranges — [Reed, Depth Precision Visualized](https://www.reedbeta.com/blog/depth-precision-visualized/) (via prior report)
- Impostors must compute and write their own depth for correct compositing — [Deceit in Depth](https://paroj.github.io/gltut/Illumination/Tut13%20Deceit%20in%20Depth.html)

### Inferences
- f32 spacing is 2⁻²³ relative: about 0.5 mm at 4 km, 8 mm at 100 km, 0.12 m at 1,000 km (arithmetic). For a body drawn as an impostor or point at those ranges that error is far below a pixel. Near bodies (rung 1) are within a few km, where errors are sub-millimetre. So per-body centres in f32 relative to the camera, and vertices in body-local f32 (the body under 4 km), are sufficient. No logarithmic depth is needed with reversed float Z.
- Pitfall: compute `centre_rel = (body_pos_f64 − camera_pos_f64) as f32` on the CPU each frame. Never send absolute positions and subtract on the GPU.
- Impostor fragment shaders should compute the hit point in camera-relative space and project it with the same reversed infinite matrix, writing `frag_depth`. Writing depth disables early-Z for those pixels; the cost is bounded because impostors are small on screen.

### Gaps
- No source specific to wgpu precision for multi-body scenes was searched; the prior report's sources are reused.
