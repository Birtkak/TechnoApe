# Planet and space scale rendering: state of the art (late 2026) and fit for a small blocky planet

Research status: a limited pass. Search snippets were usable, but most primary pages (KSP dev diaries, Hillaire paper PDF, Schneegans paper) returned 404 or 403 on fetch, so several items below rest on search-result summaries only. Items marked "unverified background" are recalled from general knowledge, not sourced in this pass; treat as leads to confirm.

## Terrain LOD selection on a sphere (quadtree, CDLOD, clipmaps, CBT, GPU-driven)

### Takeaway
Dupuy's concurrent binary trees (CBT) now run an Earth-sized planet at about 64k triangles and under 2 ms on an AMD 6800 XT, but need f64 vertex positions and a compute-driven pipeline; CDLOD-style quadtrees of fixed grids with vertex-shader morphing are the older, CPU-light, tessellation-free option that wgpu can do today.

### Cited Findings
- CBT (Dupuy 2020) builds/updates binary trees in parallel on the GPU, applied to longest-edge bisection; speedup scales roughly with processor count — [Eurographics DL](https://diglib.eg.org/handle/10.1145/3406186)
- 2024 follow-up (Dupuy and Benyoub, "Concurrent Binary Trees for Large-Scale Game Components") extends CBT to arbitrary polygon meshes via halfedges and removes the old limit on subdivision depth; triangulation under 0.2 ms on console-class hardware — [arXiv 2407.02215](https://arxiv.org/html/2407.02215v1), [Intel article](https://www.intel.com/content/www/us/en/developer/articles/technical/cbt-for-large-scale-game-components.html)
- Planet demo: Earth-sized planet from a regular dodecahedron base (60 root bisectors), refined to about 49 pixels per triangle, about 64k triangles in view; vertices projected to a sphere and displaced by four FFT wave layers; visibility buffer plus hardware rasterisation — [arXiv 2407.02215](https://arxiv.org/html/2407.02215v1)
- Timings on AMD 6800 XT: planet update 0.1 ms, render 1.745 ms; moon terrain update 0.084 ms, render 1.863 ms — [arXiv 2407.02215](https://arxiv.org/html/2407.02215v1)
- Tree depth D = 17 for planet and moon scenes (typical 16 to 19; original used 27); memory about 7 MiB at D = 17 — [arXiv 2407.02215](https://arxiv.org/html/2407.02215v1)
- Limitations stated by the authors: world-space vertex positions need double precision (single precision gives visible artifacts, double makes the update dearer); each bisector gets at most one refine or decimate per update, so the mesh converges over several frames; decimation is conservative — [arXiv 2407.02215](https://arxiv.org/html/2407.02215v1)
- Cracks: newest-vertex bisection keeps topology conforming at all times through compatibility chains; no separate crack fix described — [arXiv 2407.02215](https://arxiv.org/html/2407.02215v1)
- KSP2 uses CBT as its "next-generation terrain system"; one GPU-time breakdown in a test scene put terrain as the largest share of 29.94 ms total (hardware not retrieved) — [KSP Developer Insights #18 via search result](https://kerbalspaceprogram.com/news/developer-insights-18-graphics-of-ksp2-early-access)
- A KSP2 graphics engineer said (Reddit, secondhand) tree depth must grow with terrain size and that they did not intend to tessellate a whole planet at once — [KSP forum/Reddit thread listing](https://forum.kerbalspaceprogram.com/topic/205930-developer-insights-12-%E2%80%93-planet-tech)
- CDLOD (Strugar 2010): LOD chosen from exact 3D distance to the viewer, uniform across the mesh; a quadtree of regular grids (like Ulrich); vertices morph between levels in the vertex shader, which also handles seams between different-LOD tiles without stitching; source is DX9-era — [CDLOD repo](https://github.com/CarsF/CDLOD), [tschie demo](https://github.com/tschie/terrain-cdlod), [GameDev.net thread](https://gamedev.net/forums/topic/704946-lod-for-procedural-terrains/)
- KSP2 cross-fades between two LOD meshes with a dither rather than geometry morphing, and builds mesh vertices relative to the floating origin — [KSP Developer Insights #12 via search result](https://www.kerbalspaceprogram.com:443/news/dev-diaries-developer-insights-12-planet-tech)

### Inferences
- wgpu has no tessellation shaders, so GPU tessellation is out; CBT is the compute-shader route (needs indirect draws, atomics, storage buffers; all available in wgpu) but the f64 requirement does not map to GPU on wgpu (no f64 in WGSL), so positions would be built camera-relative in f32 from a CPU-side f64 origin or quantised.
- On a 4 km planet, f32 precision at the planet scale is already about 0.25 to 0.5 mm at 4000 m (24-bit mantissa: 4096 m / 2^23 = 0.5 mm), so the f64 problem that forces CBT papers to doubles is much weaker; plain camera-relative f32 is probably enough, only the orbit to moon range needs f64 on the CPU.
- For a blocky 1 m grid, a quadtree per cube face with power-of-two block aggregation (1 m, 2 m, 4 m ... cells) matches the data naturally, so a CDLOD/chunked scheme beats triangle-bisection (CBT's strength is smooth heightfields and arbitrary meshes). Unverified: no source in this pass discusses blocky LOD specifically.

### Gaps
- Ulrich chunked LOD, Losasso and Hoppe clipmaps, spherical clipmaps, Far Cry 5 and Horizon GPU-driven terrain: not searched or fetched; no cited numbers.
- Horizon culling math and savings on a small planet: not found; derivable (horizon angle from radius R and altitude h is acos(R/(R+h)); at 4 km radius and 1.7 m eye the horizon is about sqrt(2*R*h) = 117 m on flat ground; the brief's 180 m probably assumes more height), but no source.
- KSP2 hand-over distance numbers and pop-in complaints: sources 404/403.

## How shipped games do it (KSP, Outer Wilds, Space Engineers, No Man's Sky, Star Citizen, Elite, big_space)

### Takeaway
Shipped games all use a different representation at each range (near voxel/mesh chunks, mid LOD terrain, far impostor or scaled mesh) and hide hand-overs with dither cross-fades or fog and atmosphere; only KSP2 and the Space Engineers 2 devs gave findable detail in this pass.

### Cited Findings
- KSP2: older "PQS" style approach described as basic for distant planets, a different approach up close; planets move relative to the floating origin; mesh vertex data kept origin-relative to avoid large transform values; dither cross-fade between LOD meshes — [KSP Developer Insights #12 via search result](https://www.kerbalspaceprogram.com:443/news/dev-diaries-developer-insights-12-planet-tech)
- Space Engineers 2 (VRAGE3): GPU-driven render pipeline and volumetric environment aimed at seamless space-to-planet travel; planets still defined by a heightmap sampled once per 8 voxels, with overhangs now possible in SE2; flora draw distance extended through the VRAGE3 render system; earlier VRAGE voxel LOD described as multi-level transitions, replacing a two-level system — [Keen VRAGE page and dev diaries via search](https://blog.marekrosa.org/2025/12/mareks-dev-diary-december-11-2025/), [SE1 super-large-worlds post (2014)](https://blog.marekrosa.org/2014/12/space-engineers-super-large-worlds_17/)
- No Man's Sky: Innes McKendrick's GDC 2017 talk covers voxel generation, polygonisation, texturing, population; only voxels near the player are active — [GDC Vault](https://gdcvault.com/play/1024265/Continuous-World-Generation-in-No)
- Elite Dangerous Odyssey (2021): layered terrain zones that follow flow patterns of the layer above for a seamless landscape; PBR materials with atmosphere, star and personal lighting all consistent; a simple sky shader for tenuous atmospheres; player reports of tiling/repetition up close (opinion) — [PC Gamer](https://www.pcgamer.com/heres-how-frontier-rebuilt-a-galaxys-worth-of-planets-for-elite-dangerous-odyssey), [Frontier forum](https://forums.frontier.co.uk/goto/post?id=8957363)
- Star Citizen: planet tech v4 (CitizenCon 2949) builds terrain from temperature and humidity; planets streamed on demand at multiple LODs; v5 is described as a rework that moves generation largely to the GPU; one forum commenter's claim that terrain is sent to the GPU as a texture is speculation — [PC Gamer](https://pcgamer.com/star-citizens-procedurally-generated-planets-showcased-at-citizencon), [PC Games Hardware](https://www.pcgameshardware.de/Star-Citizen-Spiel-3481/News/Star-Citizen-411-plant-grossen-Technik-Sprung-Planeten-lebendiger-1551216/)
- Bevy `big_space`: integer grid cells extend Transform with up to 128 bits of precision; only the GlobalTransform used for rendering is f32 relative to a FloatingOrigin entity's cell; worst-case precision 0.5 mm with the right integer type; planets and their surface objects should share one grid — [big_space](https://github.com/aevyrie/big_space), [docs.rs](https://docs.rs/crate/big_space/latest/source/src/lib.rs)

### Inferences
- A planet at 4 km radius plus a moon at orbital distance needs only two coordinate tiers: planet-local f32 and a CPU f64 (or i64 cells) space for orbits; big_space's grid design is a good model (it is Bevy-specific but the idea ports directly).
- None of the games above is a 1 m block-planet at 4 km; Astroneer, Eco, Outer Wilds, Dual Universe, Starfield, Planetary Annihilation, Empyrion, Outerra, I-Novae: no sources found.

### Gaps
- Outer Wilds floating origin/LOD: a GamesRadar making-of mention only; no technical source found ([GamesRadar](https://www.gamesradar.com/the-making-of-outer-wilds)).
- KSP scaled space swap distances; NMS 2024 Worlds update; Star Citizen numbers; Astroneer, Eco, Dual Universe, Starfield, Outerra: not found.

## Scaled space, impostors, sub-pixel objects

### Takeaway
Sub-pixel flicker comes from pixel-coverage aliasing; the fix is to distribute luminance by solid angle over a soft footprint rather than a single-pixel point.

### Cited Findings
- Cause: below one pixel a sprite flips on and off with small camera moves ("twinkly") — [Babylon forum](https://forum.babylonjs.com/t/minimum-sprite-rendering-size-at-great-distances/13616), [three.js forum](https://discourse.threejs.org/t/objects-jitter-when-too-far-from-camera/21011)
- Schneegans, Kreskowski and Gerndt, "Smaller than Pixels: Rendering Millions of Stars in Real-Time" (Eurographics 2025 short paper): compute luminance from the solid angle of geometric proxies; either spread luminance over a whole pixel or draw proxy geometry; single-pixel stars need a glare filter and show jumps between pixel positions — [Eurographics DL](https://diglib.eg.org/items/fc13d662-0f6a-4a23-9ae2-d7f1ec1afc78/full)
- Practical: a Unity developer draws stars at about 3 pixels with a blurred spot texture; Gaia Sky uses billboard quads with a per-star size from magnitude rather than GL_POINTS — [Unity forum](https://discussions.unity.com/t/rendering-emmisive-objects-stars-as-minimum-one-pixel-no-matter-how-far-away-it-is/674823), [Gaia Sky docs](https://gaia.ari.uni-heidelberg.de/gaiasky/docs/3.7.3/Star-rendering.html)

### Inferences
- Same rule works for distant ships, stations and other players: when projected size is under about 2 to 3 px, draw an energy-conserving soft quad whose peak brightness is scaled by area/coverage (and fade the mesh out), so the swap from mesh to dot does not pop.

### Gaps
- Planet-as-disc impostor swap distances, baked cube map impostors, phase/atmosphere-rim consistency: no source found in this pass.

## Precision (floating origin, reverse-Z, log depth)

### Takeaway
Reverse-Z with a float depth buffer and an infinite far plane, plus camera-relative transforms, is the accepted baseline; it is not a drop-in change for shadows and clustered or volumetric techniques.

### Cited Findings
- Reverse-Z (near maps to 1, far to 0) with a floating-point depth buffer spreads precision evenly because floats are densest near 0; use a greater depth test — [Nathan Reed / NVIDIA "Depth Precision Visualized"](https://www.reedbeta.com/blog/depth-precision-visualized/), [Wikipedia Z-fighting](https://en.wikipedia.org/wiki/Z-fighting)
- Infinite far plane mainly removes far clipping and simplifies the math; it adds little precision change by itself — [Nathan Reed](https://www.reedbeta.com/blog/depth-precision-visualized/)
- Caveats: reverse-Z changes shader depth math and shadow tuning; clustered lighting or volumetrics assume a finite far plane — [Three.js forum thread](https://discourse.threejs.org/t/reverse-z-infinite-projection/88394), [Z-buffer analysis](https://zero-radiance.github.io/post/z-buffer)
- Floating origin: transform the world around a fixed camera; precision halves for every power of two of distance — [Wikipedia](https://www.wikiwand.com/en/articles/Floating_origin)

### Inferences
- wgpu supports Depth32Float and any compare function, so reverse-Z infinite is straightforward. Near plane around 0.05 to 0.1 m for first person with far at infinity covers hand to moon. Log depth is not needed.
- Keep f64 on the CPU for body positions, camera-relative f32 for everything drawn; render the moon and far bodies with a rescaled pass only if a single depth range runs out (unlikely with reverse-Z float32).

### Gaps
- Brano Kemen logarithmic depth, multi-partition depth, Unreal LWC, Godot docs: not fetched. Shadow-map and water pitfalls under floating origin: no source.

## Atmosphere, haze, clouds

### Takeaway
Hillaire 2020 (LUT-based, no high-dimensional tables, updated each frame, works ground to space) is the standard cheap choice; no millisecond figure was retrieved.

### Cited Findings
- Hillaire (EGSR 2020, "A Scalable and Production Ready Sky and Atmosphere Rendering Technique"): physically based, ground to space views, no high-dimensional LUTs; transmittance LUT, multiple-scattering LUT, sky-view LUT, and an aerial perspective LUT; the atmosphere can change dynamically with no heavy LUT rebuild; per-frame updates (can be tuned to look like Mars); limitations include horizon LUT sampling artifacts and no soft volumetric shadows — [Eurographics DL](https://diglib.eg.org/handle/10.1111/cgf14050), [SIGGRAPH 2020 slides](https://blog.selfshadow.com/publications/s2020-shading-course/hillaire/s2020_pbs_hillaire_slides.pdf)
- Bruneton 2008/2017 precomputed scattering evaluates in constant time at runtime from 3D/4D tables; the 2017 reference implementation is documented but gives no timings — [Bruneton](https://ebruneton.github.io/precomputed_atmospheric_scattering), [HAL](https://hal.archives-ouvertes.fr/inria-00288758)
- Open-source LUT pipeline (transmittance, multi-scatter, sky view) available as reference — [pl-sky](https://github.com/hoffstadt/pl-sky)

### Inferences
- On a 4 km planet, scale heights must be exaggerated (an Earth-like 8 km Rayleigh scale height would exceed the planet radius); since Hillaire's model takes radius and scale heights as parameters, the same pipeline works with planet radius 4 km and scale heights of a few hundred metres to ~1 km, so haze can legitimately hide the far field at distances of kilometres.
- Hillaire's LUTs are small (low-res 2D/3D) so cost is mostly the per-pixel sky-view/aerial perspective sampling; expected well under 1 ms on a 3070 (unverified, no number sourced).

### Gaps
- ms cost on mid-range GPUs, Nubis cloud numbers, cheap cloud alternatives: not found.

## Far surface (baked map, ray-marched heightfield, water, shadows, edits)

### Takeaway
No source found in this pass.

### Cited Findings
- (none)

### Inferences
- A baked cube-map (height, albedo, normal/material with mips) is the natural far field and orbit view; edits could be patched into it by a tile-update queue from the server's changed-chunk list. Unverified design suggestion.

### Gaps
- Heightfield ray-marching on a sphere, horizon-angle maps, eclipse shadows, night lights, keeping far field in step with edits: not searched.

## Small things at long range (HLOD, impostors, trees, relevance)

### Takeaway
No source found in this pass beyond the star/point-rendering findings above.

### Cited Findings
- SE2 reports extended flora draw distance via its render system (mechanism not given) — [Marek Rosa dev diary Dec 2025](https://blog.marekrosa.org/2025/12/mareks-dev-diary-december-11-2025/)

### Inferences
- Dither cross-fades (as KSP2 uses between LOD meshes) are a CPU-cheap way to avoid pop on approach.

### Gaps
- HLOD for bases, tree impostors/canopy colour baking, network relevance vs draw range: not researched.

---

# SECOND PASS (2026-11-30): gap filling

Read-status key: [READ] = I read the page or extracted PDF text myself; [SNIPPET] = only a search-result snippet; [SECONDARY] = forum or community post. Many first-party pages (KSP dev diaries, Hillaire PDF via WebFetch, KSP wiki) were 404/403/Anubis-blocked and were not retried; web.archive.org is blocked for the fetch tool.

## Far bodies and the swap ("scaled space"): KSP1/KSP2 and others

### Takeaway
KSP1 swaps between a local PQS terrain and a separate low-poly "ScaledSpace" copy of each planet, kept in a separate layer, with a configurable fade band; KSP2 cross-fades two LOD meshes with a dither. For other games I found no developer-sourced swap distances: Space Engineers shows far planets as a flat texture (player-reported), Planet Nomads renders only the visible side via an octree.

### Cited Findings
- KSP1 uses a ScaledSpace layer separate from local space; one forum poster says KSP scales planets down 6000:1 in ScaledSpace (a user claim, not a developer statement) and that the game swaps in a relatively low-poly representation of a planet when the camera is far — [KSP forum: ScaledSpace subscenes thread](https://forum.kerbalspaceprogram.com/topic/66458-question-regarding-quotscaledspacequot-subscenes-in-ksp-in-unity-maybe-the-modders-know), [KSP wiki Making Planets](https://wiki.kerbalspaceprogram.com/wiki/Tutorial:Making_Planets) [SNIPPET/SECONDARY; the wiki page itself was Anubis-blocked]
- Swap is configurable per body in Kopernicus: `fadeStart` = altitude (m) where the transition to ScaledSpace begins, `fadeEnd` = altitude where it ends; one modder's example is scaled version fades in 25 km to 30 km, PQS fades out 30 km to 120 km; rule of thumb: the scaled version must be fully in before the PQS begins to fade out. These are modder configs, not stock values — [Kopernicus wiki ScaledVersion](https://kopernicuswiki.github.io/wiki/main/ScaledVersion.html), [Sigma-Dimensions issue](https://www.github.com/Sigma88/Sigma-Dimensions/issues/77) [SNIPPET/SECONDARY]
- Known failure modes: scaled mesh not matching the PQS on lumpy/asteroid-like bodies; ground transparent inside the fade band; stale cache after texture changes — [KSP forum thread](https://forum.kerbalspaceprogram.com/topic/156989-kopernicus-pqs-planetmoon-problemsdisappears) [SNIPPET/SECONDARY]
- KSP API: `PQS.SetScaledMeshTransition` exists with a dither scale, so even KSP1's transition was dithered — [KSP API docs](https://schlosrat.github.io/api/KSP.Rendering.Planets.PQS.html) [SNIPPET]
- KSP2: cross-fade dither between two LOD meshes and vertex data generated relative to the floating origin; the "basic approach" is used from far, not up close — [KSP Developer Insights #12](https://www.kerbalspaceprogram.com:443/news/dev-diaries-developer-insights-12-planet-tech) [SNIPPET; page 404/403 on fetch]
- Space Engineers (1 and 2): a player says far planets are drawn as a flat texture that gains volume on approach, used for performance, and asks for the swap distance to grow 2 to 3 times; no Keen statement found — [Keen SE2 support topic 53910](https://support.keenswh.com/spaceengineers2/pc/topic/53910-increasing-the-drawing-distance-of-a-volumetric-territory) [READ, player feedback only, 0 replies]
- Space Engineers community theory that draw distance follows a tangent plane rather than a sphere — [Steam discussion](https://steamcommunity.com/sharedfiles/filedetails/comments/1296003427) [SNIPPET/SECONDARY]
- Planet Nomads (Unity, voxel spherical planets, about 120 km diameter, 1 m minimum voxel): octree of chunks 16 m to 128 km, each 16x16x16 voxels; only the part around the player, or the visible side of the planet from air or space, is rendered; modified marching cubes; ground visibility about 2 km — [Game Developer article](https://gamedeveloper.com/programming/bending-unity-to-carry-spherical-voxel-planets-in-planet-nomads) [READ]
- Elite Odyssey: Frontier says atmosphere, star and personal light work together consistently; no swap numbers found — [PC Gamer](https://www.pcgamer.com/heres-how-frontier-rebuilt-a-galaxys-worth-of-planets-for-elite-dangerous-odyssey) [SNIPPET]
- UE Sky Atmosphere handles ground to space by design: aerial perspective froxels with a "View Distance Scale" so distant surfaces look thicker from altitude; Planet Top / Center transform modes; only one planetary atmosphere at once; disabling LUT optimisations for space transitions can cause hitches and artifacts — [Epic docs](https://dev.epicgames.com/documentation/unreal-engine/sky-atmosphere-component-in-unreal-engine) [READ]

### Inferences
- Lighting consistency across a swap means both representations use the same sun direction, atmosphere parameters and terminator model; the cheapest robust way is for the far representation to sample the same baked cube map the near terrain came from, so the fade is between two renderings of identical data. (No source.)
- Fade bands scale with planet radius: KSP's example bands (25 to 120 km on a body of roughly 600 km radius, radius from general knowledge, unsourced) are about 0.04 to 0.2 R, so a 4 km planet's equivalent is roughly 160 to 800 m altitude, i.e. the swap happens during the ground-level climb, not at orbit.
- Dither cross-fade needs no sorted transparency and keeps depth writes, so it is the CPU-cheap hand-over; it costs overdraw of both meshes in the band.

### Gaps
- Stock KSP1 fade altitudes, ScaledSpace mesh resolution, scaled texture sizes (pages blocked or not found).
- Swap distances for Star Citizen, Elite, NMS, Outer Wilds, Starfield.
- Cloud and rim consistency across a swap: no source found.

## Small planets: Outer Wilds, Astroneer, Eco

### Takeaway
No primary technical source (GDC/Unite talk or post-mortem) on Outer Wilds rendering or LOD was findable; Astroneer gave only generation notes; Eco nothing. Treat as an open gap.

### Cited Findings
- Outer Wilds: began as Alex Beachum's USC thesis prototype in Unity; planets conceived early; Brittle Hollow was the most troublesome — [GamesRadar](https://www.gamesradar.com/the-making-of-outer-wilds) [SNIPPET]
- Outer Wilds gravity: only the sun follows true inverse-square; planet gravity falls off quickly because planets are island-sized and tens of kilometres apart; an unverified claim that planet gravity scales linearly — [PC Gamer](https://www.pcgamer.com/how-to-build-a-black-hole/), [Tildes](https://tildes.net/~games/1iyz/an_astrophysicist_attempts_to_measure_the_physics_of_outer_wilds) [SNIPPET/SECONDARY]
- "Floating origin in Outer Wilds" is only a Reddit commenter's guess that the scene moves around the camera — [r/howdidtheycodeit](https://lr.eu.psf.lt/r/howdidtheycodeit/comments/1cz8fr3/how_did_they_make_the_stranger_in_outer_wilds) [SNIPPET/SECONDARY, speculation]
- A fan guide says about 276 m for Timber Hearth without saying radius or diameter; unreliable — [indiegameculture](https://indiegameculture.com/guides/outer-wilds-planets-guide) [SNIPPET, low reliability]
- Astroneer (UE4): generation rewritten during Early Access to layered noise that generates terrain and objects on the fly without needing neighbours; the old design built each planet from an actor hierarchy that limited complexity — [Unreal Engine developer interview](https://www.unrealengine.com/en-US/developer-interviews/inspired-space-inside-the-development-of-astroneer) [SNIPPET]
- Eco: nothing found.

### Inferences
- Outer Wilds and Astroneer fit "small planet defined by a function, generated on the fly"; the project's baked map is a different choice, so their orbit views cannot be copied directly. (Inference.)

### Gaps
- All primary material on Outer Wilds rendering/LOD/physics, Astroneer's orbit view, Eco's planet rendering. Suggest the developer check Unity's Mobius creator spotlight and Mobius interviews.

## Atmosphere and cloud cost

### Takeaway
Hillaire's slides report, on an NVIDIA GTX 1080, about 0.14 ms for sky render at 720p and about 1 ms to build the LUTs (slide layout scrambled, see below); implementation LUT sizes are 256x64 transmittance, 32x32 multiple scattering, about 192x108 to 256x128 sky-view and a 32x32x32 aerial perspective volume. Full Nubis volumetrics cost 0.2 to 5 ms on a console, so a bounded thin layer is the cheap path.

### Cited Findings
- Hillaire SIGGRAPH 2020 slide 22 (text extracted from the PDF by pdftotext): "NVIDIA 1080: Render sky & atmosphere @720p = 0.14ms; Lut cost = 1.03ms; Total cost = 0.31ms". The figures do not add up as written; the layout is scrambled (probably separate daytime and sunset columns, or PC and mobile columns), so quote 0.14 ms and about 1 ms as indicative, not exact — [Hillaire slides](https://blog.selfshadow.com/publications/s2020-shading-course/hillaire/s2020_pbs_hillaire_slides.pdf) [READ via pdftotext]
- Same slides: LUTs decouple cost from screen resolution; the transmittance LUT can use lower resolution/fewer samples on mobile; limitations include LUT sampling artifacts at the horizon; clouds are not reasonably achievable on mobile; reference code at github.com/sebh/UnrealEngineSkyAtmosphere (sky plus path tracer; README has no timings) — same PDF [READ]; [sebh repo](https://github.com/sebh/UnrealEngineSkyAtmosphere) [READ]
- Reimplementation LUT sizes: transmittance 256x64, multiple scattering 32x32, sky-view 256x128 (another project 192x108), aerial perspective 32x32x32 RGBA16F froxels; sources warn to check against the paper — [RaylibGame issue](https://github.com/DKoelzer01/RaylibGame/issues/142), [pmndrs/sky](https://github.com/pmndrs/sky/blob/main/PLAN.md) [SNIPPET]
- A C++/DX11 reimplementation measured sky-view LUT generation 0.036 ms and aerial perspective LUT 0.03 ms (no volume shadow) on a GTX 1060 — [AirGuanZ/AtmosphereRenderer](https://www.Github.com/AirGuanZ/AtmosphereRenderer) [SNIPPET, third party]
- UE docs: aerial perspective LUT is a 3D froxel volume ("use caution" raising its size); default start distance 100 m skips shading nearer pixels; Earth defaults 6360 km ground radius, 100 km atmosphere height, Rayleigh 8 km, test planets use 300 km radius; a forum poster advises shrinking the default 96 km depth range to about 5 km; docs give no ms — [Epic docs](https://dev.epicgames.com/documentation/unreal-engine/sky-atmosphere-component-in-unreal-engine) [READ], [UE forum](https://forums.unrealengine.com/t/sky-atmosphere-rendering-costs/143729) [SNIPPET]
- UE forum reports (2020, hardware unstated): "8 ms extra GPU draw time" with Sky Atmosphere plus an updating SkyLight; editor FPS about 100 to 70 with atmosphere plus volumetric fog; not attributable to the atmosphere alone — [UE forum](https://forums.unrealengine.com/t/sky-atmosphere-rendering-costs/143729) [READ, low reliability]
- Per-pixel transmittance is needed for a correct terminator and moon shadowing in UE — [Epic docs](https://dev.epicgames.com/documentation/unreal-engine/sky-atmosphere-component-in-unreal-engine) [READ]
- Clouds: Horizon Zero Dawn ray-marched clouds cost 0.2 to 5 ms depending on view (2015); Nubis 2017 optimisation chain 60+ ms base, 22 ms parallelised, 3.34 ms after march optimisations, 1.2 ms after excluding hidden pixels against a 2 ms budget; bounding the march to the ray segment inside the layer is the main saving; lighting multiplies cost (64 density steps with 4 light steps = 256 steps) — [Schneider 2015](https://www.advances.realtimerendering.com/s2015/The%20Real-time%20Volumetric%20Cloudscapes%20of%20Horizon%20-%20Zero%20Dawn%20-%20ARTR.pdf), [Nubis 2017](https://advances.realtimerendering.com/s2017/Nubis%20-%20Authoring%20Realtime%20Volumetric%20Cloudscapes%20with%20the%20Decima%20Engine%20-%20Final%20.pdf), [Nubis Cubed 2023](https://advances.realtimerendering.com/s2023/Nubis%20Cubed%20(Advances%202023).pdf) [SNIPPET; hardware not stated in the snippets]
- NMS Worlds Part I (17 July 2024): rebuilt volumetric clouds with finer detail and sun-tied cloud shadows, new water system, trees/rocks/grass moved to a GPU-based system, DLSS3 — [Sixth Axis](https://www.thesixthaxis.com/2024/07/17/no-mans-sky-worlds-part-i-update-adds-major-world-improvements/), [NMS update page](https://nomanssky.com/worlds-part-i-update) [SNIPPET]

### Inferences
- On a 3070 the Hillaire pipeline should cost well under 1 ms (small, resolution-independent LUTs); the model takes radius and scale heights as parameters (UE's 300 km test planet shows it is not tied to Earth's size) but nothing sourced goes down to 4 km; scattering coefficients must be raised so optical depth over a shortened scale height stays Earth-like. (Inference.)
- A small-planet cloud shell is a thin spherical layer: bound the march to the shell segment, or fall back to a baked cloud texture with parallax; no measured ms found for shell-only clouds.

### Gaps
- The paper's own Sections 5.3 and 7.2 timing tables (PDF fetch blocked); PS4/Xbox figures; measured thin-shell cloud cost.

## Quadtree / clipmap planet terrain, horizon culling

### Takeaway
Horizon culling against a sphere is a two-condition point test; Cesium reported over half of whole-Earth tiles below the horizon and about 15% fewer tiles than its earlier bounding-sphere test. On a 4 km planet the saving is large from low altitude (derived below).

### Cited Findings
- Cesium horizon culling (Stoner, 2013): work in ellipsoid-scaled space (sphere becomes unit); with camera C, target T, h = |C|^2 - 1, VT = T - C, d = -(VT . C): occluded if d > h and d^2/|VT|^2 > h; over half the tiles below the horizon in the example; about 15% fewer tiles drawn than the earlier min-radius bounding-sphere test; static geometry only; terrain below the ellipsoid can be wrongly culled with aggressive occludee points — [Cesium blog](https://cesium.com/blog/2013/04/25/horizon-culling/) [READ]
- Follow-up gives the per-tile occludee point — [Cesium blog](https://cesium.com/blog/2013/05/09/computing-the-horizon-occlusion-point/) [SNIPPET]
- Ulrich chunked LOD (SIGGRAPH 2002): quadtree of pre-built chunks, low CPU load, easy texturing, out-of-core friendly; cracks fixed with skirts/flanges; pops reduced by geomorphing; no triangle counts found — [Ulrich's page](https://tulrich.com/geekstuff/chunklod.html), [copy](https://masters.donntu.ru/2011/fknt/liseenko/library/article1.htm) [SNIPPET]
- Spherical clipmaps (Clasen and Hege, EuroVis 2006): clipmap terrain on a sphere with static vertex offsets and a texture-coordinate mapping from view position; cube-map use not confirmed — [EG DL](https://diglib.eg.org/items/7b198898-fef4-4d95-9e5b-2141938ad59b/full) [SNIPPET]
- Geometry clipmaps (Losasso and Hoppe 2004): concentric rings around the viewer, toroidal addressing — [Westerteiger et al. summary](https://www.cs.ucdavis.edu/~hamann/WesterteigerGerndtHamannIRTG2011AnnualMeetingProceedingsPaperFinal11272012.pdf) [SNIPPET]
- acko.net (2009, old): cube-sphere with a quadtree per face, split/merge by need; tiles generated on demand with a 1-pixel border so normals sample neighbours and tiles match "without any additional correction"; vertices moved onto the sphere in a vertex program; 16-bit float heights too coarse beyond a few zoom levels — [acko.net](https://acko.net/blog/making-worlds-4-the-devils-in-the-details/) [READ]
- Terra (Rust, wgpu): sphere-mapped CDLOD, streams coarse tiles and adds fractal detail with wgpu compute; archived, moved to Codeberg; no numbers — [fintelia/terra](https://github.com/fintelia/terra) [READ]
- bevy_terrain: UDLOD geometry plus a Chunked Clipmap data structure; planar terrain at the time of the doc, spherical uncertain; no shadows/editing/collision yet; thesis project, doc date not shown — [development.md](https://github.com/kurtkuehnert/bevy_terrain/blob/main/docs/development.md) [READ]
- Outerra: real elevation plus fractal refinement mostly on the GPU, a variant of a quadrilateralised spherical cube; its LOD scheme not found — [GameDev.net thread](https://gamedev.net/forums/topic/643870-what-terrain-rendering-technique-does-the-outerra-engine-use/5066992/) [SNIPPET/SECONDARY]

### Inferences (derived arithmetic, not sourced)
- Horizon distance is sqrt(2 R h + h^2): R = 4000 m gives about 117 m at h = 1.7 m, about 179 m at h = 4 m (matches the brief's 180 m), about 894 m at h = 100 m.
- Visible fraction of the sphere's area from altitude h is h / (2 (R + h)): about 10% at 1 km, 25% at 4 km, 33% at 8 km. So horizon culling discards about 90% of tiles at 1 km altitude and about 75% at 4 km; per quadtree node, use a conservative occludee point (Cesium) plus a margin for terrain height. Even on the ground the cull is nearly total for the far hemisphere.
- Skirts (Ulrich) and morphing (CDLOD) are both tessellation-free and fit wgpu. For blocky terrain skirts are the safer match: geomorphing blocks looks wrong while a skirt only hides a 1 m crack.
- Quadtree selection on a 4 km planet touches hundreds of nodes per frame, a microsecond-scale CPU job.

### Gaps
- Triangle counts and ms for Ulrich/clipmap/CDLOD; Godot planet add-ons (a "Procedural Planet - Chunked LOD" asset exists, not read — [Godot asset](https://godotengine.org/asset-library/asset/4942)); other 2020 to 2026 planet engines.

## Far surface from a baked map: shadows, eclipses, night lights, edits

### Takeaway
Horizon maps give cheap far-field terrain shadows; eclipse shadows have two real-time papers (one 2025) with a precomputed shadow map and MIT code; nothing found on ray-marched heightfields on a sphere, night lights or edit patching.

### Cited Findings
- Horizon mapping: precompute per texel the maximum elevation angle in quantised directions and compare with the sun elevation at runtime; stored per point, so distant terrain geometry need not stay resident; multi-resolution pyramids index coarser levels with distance; a 2025 DLR paper maps sun elevation into the stored horizon space — [Wikipedia](https://en.wikipedia.org/wiki/Horizon_mapping), [DLR paper](https://elib.dlr.de/216096/1/hpg20251171.pdf), [MSR](https://www.microsoft.com/en-us/research/?p=344873) [SNIPPET]
- Ray-march toward the sun or line-sweep horizon angle is the alternative — [Line-sweep terrain lighting](https://rreusser.github.io/notebooks/line-sweep-terrain-lighting/) [SNIPPET]
- Eclipses: Schneegans et al., "Physically Based Real-Time Rendering of Eclipses" (CGF 2025): not limited to Earth-Moon, includes scattered light and views from inside the shadow cone, precomputes the shadow with an extended atmosphere model, MIT-licensed code; Ahlers et al., "Real-Time Rendering of Soft Eclipse Shadows": sun as a uniform sphere with limb darkening, eclipse shadow map for low cost — [Schneegans 2025](https://cgvr.informatik.uni-bremen.de/papers/cgf25/paper1037_CRC-1.pdf), [Ahlers](https://serwiss.bib.hs-hannover.de/files/2556/Ahlers_Real_Time.pdf) [SNIPPET]
- Planet Nomads stores edits as a geography-indexed R*-tree in SQLite and reloads on chunk re-entry — [Game Developer](https://gamedeveloper.com/programming/bending-unity-to-carry-spherical-voxel-planets-in-planet-nomads) [READ]
- Space Engineers: planets defined by a heightmap sampled once per 8 voxels, overhangs only in SE2; Keen QA closed "distant LOD not showing dig/refill" as Won't Fix — [Keen dev diary Dec 2025](https://blog.marekrosa.org/2025/12/mareks-dev-diary-december-11-2025/), [Keen tracker](https://support.keenswh.com/spaceengineers/pc/topic/wrong-voxel-geometry-lod-after-digrefill) [SNIPPET]; SE1 renders on more than 3 cores with GPU-driven draw calls and shadow cascades for planetary distances — [Hlousek VRAGE3 post, 2023](https://blog.marekrosa.org/2023/04/guest-post-jan-hlousek-vrage3/) [READ]

### Inferences
- An analytic eclipse test for a moon and planet is cheap: sun and occluder as discs on the sky (angular radii and separation) give the covered fraction in closed form; use the 2025 papers if penumbra with atmosphere is wanted. (Inference.)
- Edits can reach the far field as a dirty-tile queue: re-bake affected far-map texels and mips asynchronously from changed chunks, showing big craters/towers via the mid-LOD mesh until the tile refreshes; Space Engineers' "Won't Fix" suggests players tolerate stale far edits. (Inference.)

### Gaps
- Ray-marched/parallax heightfields on a sphere; night-side base lights; virtual-texture patching of edits; measured ms for horizon-map shadows.

## HLOD, impostors, Space Engineers voxel LOD, NMS 2024 (brief)

### Takeaway
Nothing sourced beyond the above; SE's known issues are a coarse, visible voxel LOD and edits not showing at distance.

### Cited Findings
- SE1 players report visible voxel LOD change about 5 m from the ground while jetpacking, with a Keen reply that no definition-file modifiers exist for voxel LOD — [Steam discussion](https://steamcommunity.com/sharedfiles/filedetails/comments/1296003427) [SNIPPET/SECONDARY]
- SE2 flora draw distance extended via VRAGE3 — [Keen dev diary](https://blog.marekrosa.org/2025/12/mareks-dev-diary-december-11-2025/) [SNIPPET]

### Gaps
- VRAGE3 voxel LOD internals and clipmap use; impostor schemes for bases and vehicles; network relevance versus draw range.

---

# Consolidated gaps after both passes (updated list)

Closed or partly closed: horizon culling test and savings (sourced test, derived small-planet numbers); Hillaire timing (one slide, ambiguous layout) and LUT sizes (third-party); cloud cost (HZD and Nubis numbers); eclipse and horizon-map references; KSP1 swap mechanism (modder-level, not stock numbers); Terra and bevy_terrain status.

Still open:
- Stock KSP1 scaled mesh resolution, texture sizes and fade altitudes; KSP2 hand-over distances (first-party pages blocked).
- Outer Wilds, Astroneer and Eco rendering/LOD for tiny planets (no primary source found); Starfield, Dual Universe, Empyrion, I-Novae, Planetary Annihilation, Star Citizen and Elite swap details.
- Hillaire paper's own performance tables (Sections 5.3 and 7.2); measured thin-shell cloud cost.
- Ulrich, clipmap and CDLOD triangle counts and ms; Godot planet add-ons; current Bevy planet projects.
- Ray-marched or parallax heightfields on a sphere; night-side lights; patching edits into a baked far map; HLOD and impostors for bases and vehicles; tree/canopy far representation; network relevance ranges.
- Planet-as-disc impostor construction and phase/rim/cloud consistency across the swap (only inference given).
- Reverse-Z pitfalls with shadows, water and particles under floating origin; Brano Kemen log-depth; Unreal LWC (not searched).
