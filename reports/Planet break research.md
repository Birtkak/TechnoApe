# Break planets with cells, laws, and welds

Stage 4b already has proven methods in every area, and most of them make the in-flight plan simpler. **Physics:** Leinhardt & Stewart's universal disruption law (LS12) is the standard. It says a strike that carries exactly the binding energy 3GM²/5R does not shatter a strengthless planet. On our estimate it removes about a quarter of the mass and leaves one body with roughly 74%, which fits the "biggest piece stays Terra" call. **Representation:** the strongest finding is that step 4a's hemisphere remap stands alone next to standard fracture practice. Every fracture tool cuts with convex (Voronoi) half-space cells, and voxel engines such as Teardown move a broken piece's own voxels as a rigid body. A fragment should therefore be "the parent's own grid inside a cell, moved rigidly". **Simulation:** for the n-body, keep step 3's velocity Verlet, but do direct pairwise gravity instead of a tree, weld resting pieces into compounds, and put Terra itself into the simulation instead of on rails. **Rendering:** a ladder of forms ending in ray-traced sphere impostors and points draws all 1024 bodies, so the 256 slots only limit how many bodies are resident in full detail. Two numbers drive the design. First, with 1024 bodies, about 72% of the ejected mass falls below the resolution limit (an estimate from the power law) and needs a stated place to go. Second, sending every piece's full state every second costs roughly 100 KB/s per client (estimate). Throughout, numbers we derived ourselves are marked as estimates.

## Energy sets the mass lost; resolution sets the count

**Recommended model.** Port LS12 directly. It is the parametric model that collisional-evolution codes use instead of running simulations ([Ševeček et al. 2017](https://ar5iv.arxiv.org/html/1803.10666)). The steps:

1. Compute the specific energy in the centre-of-mass frame: **Q_R = 0.5 μV²/M_tot**, with μ the reduced mass ([LS12](https://ar5iv.arxiv.org/html/1106.6084)). It is not the meteor's kinetic energy over the target mass.
2. Compare Q_R with the threshold **Q_RD* = c*·(3GM_tot/5R)/M_tot**. For strengthless planet-sized bodies, **c* = 1.9 ± 0.3** ([LS12](https://ar5iv.arxiv.org/html/1106.6084)). With our scaled-up G, material strength is negligible, so this applies to Terra.
3. Apply the mass-ratio correction [(γ+1)²/4γ]^0.852. Small impactors need much more energy than equal-mass ones ([LS12](https://ar5iv.arxiv.org/html/1106.6084)). At γ = 0.01 the factor is about 16 (estimate). So "strike energy above E_bind" undercounts how hard a small meteor must hit by an order of magnitude.
4. The largest remnant then follows **M_lr/M_tot = 1 − 0.5·Q_R/Q_RD*** below 1.8 Q_RD*, and **0.24·(Q_R/Q_RD*)^−1.5** above it. The scatter is about 10% for head-on hits ([LS12](https://ar5iv.arxiv.org/html/1106.6084)).
5. Mapped onto our threshold: a strike exactly at E_bind leaves about 74% in Terra. Losing half the mass takes about 1.9 E_bind. The super-catastrophic regime starts near 3.4 E_bind (estimates).

**The fragment tail and piece count.** The remaining fragments follow one cumulative power law, **N(>r) ∝ r^−2.85**, and the second-largest piece is about 0.026 of the ejected mass ([LS12](https://ar5iv.arxiv.org/html/1106.6084)). This is the main modelling problem. With a slope below 3, most of the ejected mass sits in small bodies. With 1024 bodies only about 28% of it is resolved, and resolving half of it would take about 10⁶ bodies (estimates). So the count is set by the smallest piece we choose to keep, not by the physics. "Energy decides piece count" still holds: at a fixed smallest-piece cut, **N grows roughly linearly with Q_R/Q_RD*** and saturates in the super-catastrophic regime (estimate).

**Where the unresolved mass goes.** The plan has no home for this mass, and it needs one:
- Bound dust inside the Roche limit (about 2.5–3 R) becomes a ring drawn as GPU particles.
- Bound mass outside it returns to the nearest large body.
- Unbound mass is removed.

Canup's moon-forming runs give the matching outcome: material outside the Roche limit tends to form a single moon ([Canup 2004](https://www.boulder.swri.edu/~robin/canup2004a.pdf)).

**Speeds.** Draw speeds in units of the escape speed, with an exponential tail ([LS12](https://ar5iv.arxiv.org/html/1106.6084)), then correct them so total momentum is conserved.

**What settles.** Do not script the settled state. Above about 1 km, the pieces reaccumulate into rubble piles because their relative speeds are below escape speed ([Benz & Asphaug 1999](https://ar5iv.labs.arxiv.org/html/astro-ph/9907117)). The same process makes satellites around the remnant and bound pairs among escaping pieces ([Durda et al. 2004](https://experts.arizona.edu/en/publications/the-formation-of-asteroid-satellites-in-large-impacts-results-fro/)). Reaccumulation time scales as 1/√(Gρ) ([Michel et al. 2015](https://ar5iv.arxiv.org/html/1502.03929)), so our stronger G shortens it from hours to minutes (estimate). The live n-body plus a weld rule (next sections) will produce all of this by itself.

**CPU cost:** a few hundred random draws, which is negligible.

**Risks:**
- c* for scaled G is our inference, not a published value.
- Universe Sandbox players complained when fragments became similar-sized and large ([Steam](https://steamcommunity.com/app/230290/discussions/0/5069383987781932778)). That is what a body cap does if it is not paired with a smallest-piece cut and a dust budget.

**Clumsy in the plan:**
- Terra keeps its full `interior` mass after the break and stays on rails. LS12's mass budget, real astrophysics, and "one general physics" all require Terra to lose M_tot − M_lr and recoil.

## A fragment is the parent's own grid inside a cell

**No shipped game splits a voxel planet into new orbiting bodies:**
- Outer Wilds drops an authored modular crust ([Mobius](https://www.mobiusdigitalgames.com/blog/brittle-hollow-rocks)).
- Space Engineers leaves disconnected voxels floating ([Keen feedback](https://support.keenswh.com/spaceengineers2/pc/comments/113981/vote/toggle)).
- Universe Sandbox samples fragments that are not terrain.

**What the field does have are two proven pieces:**
- **Convex cells as the cut.** Gustafsson sliced shapes with five planes randomised round the impact ([Voxagon](https://blog.voxagon.se/2014/05/13/cracking-destruction.html)). Müller et al. fracture at runtime with patterns placed at the impact point ([SIGGRAPH 2013](https://history.siggraph.org/?p=108389)). Houdini adds noise only to the inside faces, faded at the edges so neighbouring pieces still fit ([SideFX](https://www.sidefx.com/docs/houdini/dyno/voronoifracture.html)).
- **Broken voxels keep their data and move rigidly.** Teardown's voxel grids make breakage simple ([80.lv](https://80.lv/articles/teardown-developer-breaks-down-multiplayer-and-voxel-destruction-tech)), and its multiplayer replicates breaks as deterministic commands, not voxel data ([Voxagon 2026](https://blog.voxagon.se/2026/03/13/teardown-multiplayer.html)).

**Recommended approach.** Make step 4a's `Cut {dir, depth}` the one-plane case of `Cut {planes: [Plane; k], noise_seed}`. Both sides use the same predicate, so the faces match exactly:
- The parent reads `block(q)` where q is outside every cell.
- A fragment reads `parent_block(T⁻¹p)` where the point is inside its cell, and air elsewhere.

**What this replaces in step 4a:**
- `Patch`, the polar-angle remap, and `relief` scaling all go. Under the remap the player's land changes shape; with the cell, it is the same land.
- No new grid is built per fragment, and nothing is regenerated.
- Edits stay in the parent's edit store and format.
- The break is saved and sent as a rule of a few hundred bytes (cell planes, noise seed, transform), not as millions of edits. Large voxel edits are what made Space Engineers' cache grow, and that bug was closed Won't Fix ([Keen bug](https://support.keenswh.com/spaceengineers/pc/topic/permanent-performance-issues-caused-by-large-voxel-edits)).
- The same "new body from a region of the parent grid" call also serves a cave-in boulder, found by a bounded flood fill ([legalian](https://legalian.github.io/voxel/2018/03/19/voxel-continuity-algorithm.html)). That gives one mechanism with two entry points.

**CPU cost (estimates):**
- k dot products plus one noise sample per block query, with the noise skipped far from the planes.
- Only chunks that a cell boundary crosses are remeshed. Chunks wholly inside a cell move with the new model matrix, unchanged.
- This is cheaper than generating every fragment chunk from scratch through a remap.

**Risks:**
- **Tilted down.** On a fragment, "down" points at its own centre of mass, so the old surface tilts into slopes toward the rim, and blocks are no longer aligned with local up. This is physically right, and shards of 1–4 km stay irregular. Whether it plays well is a taste call for the developer.
- **Deep grid.** A cut near the centre bypasses the 400 m `AMP` clamp and `floor_r`, and the deep grid exists only from generation 9 onward. Both are needed under either option.
- **Frame rule.** The current frame rule refuses pieces with radius over about 0.2 R_T (estimate) near Terra, which conflicts with pieces of up to half Terra's mass.
- **Collision shape.** Collision still uses spheres while the shapes are cells. A per-cell bounding sphere plus a radius cubemap (see the rendering section) is the cheap fix.

**Clumsy in the plan:**
- The hemisphere remap. It is a second special-case mapping, keeps an `Arc` of the whole parent body inside each fragment, and needs its own LOD bake. The cell predicate replaces all of that with one path.

## Verlet stays; substeps, rails and snapshots change

**Integrator: keep it.** pkdgrav, the reference rubble-pile code, uses fixed-step second-order leapfrog and conserves energy to 1 part in 10⁴ ([Richardson et al.](https://ar5iv.labs.arxiv.org/html/1306.2528)). WHFast pays off only when one central mass dominates ([Rein & Tamayo 2015](https://arxiv.org/abs/1506.01084)). Hybrid integrators switch to an encounter integrator within about 3 Hill radii ([REBOUND MERCURIUS](https://rebound.hanno-rein.de/integrators/mercurius/)), which is exactly where a fresh debris swarm lives. IAS15 is worth keeping offline only, as the reference that tests the game integrator ([REBOUND IAS15](https://rebound.hanno-rein.de/integrators/ias15/)).

**Force computation: direct, not Barnes-Hut.**
- A GPU Barnes-Hut code for asteroid aggregation was slower than direct summation below N ≈ 700 and only about 2× faster at 1000 ([arXiv 1912.04197](https://arxiv.org/pdf/1912.04197)). On GRAPE-5 hardware, the tree won only from N ≥ 10⁴ ([GRAPE-5](https://arxiv.org/pdf/astro-ph/9909116)).
- At 1024 bodies there are 524k pairs. At SIMD rates ([Phantom-GRAPE](https://arxiv.org/pdf/1203.4037)) that is about 1 ms per force evaluation; scalar Rust is 3–6 ms (estimates).

**Substeps: the clumsy part (CPU win #1).** Step 3 runs 8 substeps × 20 ticks, which is 160 full evaluations a second. That costs about 16% of a core with SIMD, and roughly half to all of a core scalar (estimate). The fix is multi-rate, already listed in perf-debt: evaluate far-field gravity once per tick, and substep only contacting or close pairs.

**Contact, welds and sleep (CPU win #2).** Keep impulse contact: restitution 0 at low speed, Coulomb friction 0.6. Add the **rigid-aggregate rule** that pkdgrav adopted because merging pieces into spheres lost their shape and spin ([Michel & Richardson 2013](https://www.aanda.org/10.1051/0004-6361/201321657)):
- Pieces that stay in contact below mutual escape speed for T seconds weld into a compound: one pose, mass and momentum summed, angular momentum conserved.
- Every piece keeps its u16 index as a child with a fixed offset from the compound. That respects "a body index cannot be removed".
- Sleep works per island, as in Box2D. Persistent islands were about 70× faster than rebuilding them each step ([Catto](https://box2d.org/posts/2023/10/simulation-islands/)). Under gravity, sleep means "integrate the island as one body", not "freeze".
- Together, welding and sleep collapse the live body count soon after the break.
- A sorted sweep replaces the O(N²) contact loop.

**Rails as a hierarchy, not a time-jump shortcut (CPU win #3).** Today Kepler propagation is used only for time jumps. Use it as a mode instead: a piece inside Terra's Hill sphere and more than about 3 Hill radii from any other body goes on Kepler rails, and it rejoins the n-body on approach. **Terra itself joins the n-body** as just its biggest body. That removes the "parent does not move" rule and conserves momentum.

**Determinism.**
- Keep summation in fixed order, and parallelise one-sided per row under rayon.
- Do not use `mul_add` (Box2D turned off FMA contraction for its cross-platform determinism).
- Use its own or fixed-iteration trig in Kepler ([Catto](https://box2d.org/posts/2024/08/determinism/)).
- Basic f64 arithmetic is bit-identical on x86_64 ([bitrep](https://docs.rs/crate/bitrep/0.1.0)).

**Network sync.** Replace the 1 Hz full list with state sync plus extrapolation ([Gaffer](https://gafferongames.com/post/state_synchronization/)):
- A priority accumulator per body, highest for the body the player stands on.
- An at-rest/welded/on-rails flag in place of velocities.
- Error-bounded sends: the server runs the client's extrapolator and sends when the error grows too large.
- Immediate sends on contact, weld or split.
- Render-time error blending instead of snapping.

Gaffer's demo handled 901 cubes in 256 kbit/s. Players on a fragment stay in that body's frame, so pose corrections move the ground and the player together ([KSP Krakensbane](https://www.kerbalspaceprogram.com/ksp/api/class_krakensbane.html)).

**Risks:**
- Weld thresholds are a rule of the world and need a decision entry.
- Rails/n-body handovers must be deterministic.
- The pkdgrav merge criteria could not be read, so T and the speed threshold are ours to tune.

## Every body drawn; slots bound detail, not visibility

The earlier report, [Distant rendering and LOD options](Distant%20rendering%20and%20LOD%20options.md), already argued that "things that are not terrain need a ladder of forms". Applied to fragments, the ladder is:

| Rung | Form | Screen size (starting guess) | Shadows |
|---|---|---|---|
| 1 | Full voxel body (slot-resident) | > ~400 px | traced |
| 2 | Coarse shell, one level | ~100–400 px | traced |
| 3 | Relief-sphere impostor | ~3–100 px | analytic |
| 4 | Point of light | < ~1.5–4 px | — |

**Impostor choice.** Octahedral impostors bake material data and are relit at runtime ([Epic](https://dev.epicgames.com/documentation/en-us/unreal-engine/impostor-baker-plugin-in-unreal-engine)). Their atlases come to about 19 GB for 1024 unique fragments (estimate), so they do not fit here. A **ray-traced sphere impostor** does: it marches a small per-body cubemap of radius plus albedo and writes true depth ([gltut](https://paroj.github.io/gltut/Illumination/Tut13%20Deceit%20in%20Depth.html)), at 37–150 KB per body (estimate). With cells, that cubemap is baked from the parent's heights clipped by the same predicate, so the near and far forms agree. KSP modders hit trouble where its near and far globes did not match ([KSP forum](https://forum.kerbalspaceprogram.com/topic/156989-kopernicus-pqs-planetmoon-problemsdisappears)).

**Draw path.** wgpu 30 runs `multi_draw_indirect_count` natively on Vulkan 1.2 ([wgpu Features](https://docs.rs/wgpu/latest/wgpu/struct.Features.html)). One storage buffer of 1024 records (about 64 KB uploaded per frame, estimate) feeds a compute pass that culls bodies, picks each one's rung with hysteresis, and appends one instanced draw per rung.

**Eclipses.** Shadows between bodies in rungs 3–4 use the analytic overlap of the sun's disc and the occluder's disc as seen from each pixel: about 20 ALU per occluder (estimate), building on [Quilez](https://iquilezles.org/articles/spherefunctions/).

**Dust.** The unresolved dust from the physics section joins as a GPU particle ring.

**CPU cost:** packing the records each frame. Everything else runs on the GPU.

**Clumsy in the plan:**
- ADR 0356 draws nothing past 256 bodies, "not even as points". Slots should bound residency for rungs 1–2 only. A 10 m piece is already under 1.5 px at about 6 km (estimate), so most fragments live in rungs 3–4.

**Risks:**
- The radius cubemap assumes star-shaped pieces: every surface point visible from the centre.
- Writing depth disables early-Z for impostor pixels ([rerun](https://github.com/rerun-io/rerun/pull/6508)).
- Impostors stay out of the TLAS, so their shadows must be analytic.

## Conclusion

The four areas turn out to be one design. Convex cells define the pieces. LS12 decides their masses. Welds and rails keep the live set small. The cell predicate also feeds collision, the impostor bake, and the wire format. Each in-flight step is mostly right, and each has one special case to remove:
- Step 3: Terra on rails and the uniform substeps.
- Step 4a: the hemisphere remap.
- ADR 0356: invisible bodies past 256.

What stays open is whether play holds up on tilted shard land, and what weld threshold looks right. Both are calls for the developer, best judged from a filmed break.

## Top five recommendations

1. **Make step 4a's `Cut` a convex multi-plane cell with face noise.** A fragment is the parent's grid inside the cell under a rigid transform. Drop `Patch` and relief scaling.
2. **Drive the break with LS12.** Use Q_R in the centre-of-mass frame, c* ≈ 1.9, and the mass-ratio correction. Count follows from energy plus a smallest-piece cut. The unresolved mass becomes a ring, returns to a body, or is removed, explicitly.
3. **Put Terra into the n-body as its biggest body, losing mass and recoiling.** Use Kepler rails as a mode with a Hill-sphere re-entry test, not only as a time-jump shortcut.
4. **CPU first:** direct pairwise gravity with third-law sharing, far-field once per tick, substeps only for close or contacting pairs, welded compounds and island sleep, and a sweep broadphase.
5. **Draw every body.** The 256 slots bound rungs 1–2. Rungs 3–4 (relief-sphere impostor, point) are drawn GPU-driven for all 1024 bodies. Replace the 1 Hz full `Free` list with prioritised, error-bounded state sync.
