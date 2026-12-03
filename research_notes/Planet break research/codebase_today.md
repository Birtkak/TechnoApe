# TechnoApe codebase today: what planet breakup (ADR 0340 stage 4b) has to fit into

Read-only survey of the repository on 2026-12-02 (main at fa705d23). Sources are repository paths with line numbers.
Abbreviations: `main` = the root checkout; `destroyer wt` = `.claude/worktrees/destroyer` (branch `claude/destroyer`, step 3
**uncommitted**, ADR 0358 drafted there); `4a wt` = `.claude/worktrees/agent-ae723518027f73f35` (step 4a, **uncommitted**:
types and red tests only). Numbers marked "(computed)" are my arithmetic from cited constants, not values found in the repo.

## 1. How bodies are represented, posed, integrated and synced

### Takeaway
A "body" (planet/moon/fragment) is a `World::bodies[i]` cube-sphere grid plus a row of `data/bodies.toml`; poses are f64
(`DVec3` centre + `DQuat` rot) computed analytically from world time (Kepler circles on rails), never integrated, except
fragments: step 3 (uncommitted) gives each fragment a free state integrated by velocity Verlet on the server every 20 Hz
tick in 8 substeps, with Kepler propagation away from the state's time and a 1 Hz `ToClient::Free` full-state sync.

### Cited Findings
- Body index = row index, on the wire, in saves and in every frame; rows never reordered; home must be row 0; a body's
  `parent` is `"sun"` or a row above it, so poses are evaluated recursively down the rows — [docs/decisions/bodies-and-orbits.md:34-47](docs/decisions/bodies-and-orbits.md)
- `Pose { centre: DVec3, rot: DQuat }` (f64), `to_inertial`/`from_inertial` relative to a body's nominal grid centre — [crates/engine/src/sky.rs:99-114](crates/engine/src/sky.rs)
- `World::pose(f, t)`: home by `sky.planet(t)`, sun-circlers by `round_sun`, moons by `sky.circle(parent_centre, orbit, period, t)` (tidally locked) — [crates/engine/src/world/frames.rs:359-368](crates/engine/src/world/frames.rs)
- Each body's grid lives at a fixed place in shared coordinates: row i at `i * MOON_AT` (1e7 m on +x), gas bodies at `GAS_AT` (1e8 m), fragments at `-MOON_AT * i` (on -x); the inertial origin is -1e10 m; a frame is 1.5x the sphere of influence — [crates/engine/src/world/mod.rs:752-755](crates/engine/src/world/mod.rs); [bodies-and-orbits.md:51-53, 234-235](docs/decisions/bodies-and-orbits.md)
- Players/objects live in a body's frame; `frame_at` picks the body whose 1.5x SOI contains a point; SOI of a home moon is `0.25 * orbit`, of a moon of another body Laplace's `orbit*(m/M)^0.4` (capped at a quarter orbit) — [frames.rs:329-357](crates/engine/src/world/frames.rs)
- Floating point: f64 everywhere on the CPU; GPU gets camera-relative f32 with reversed-Z infinite depth (no fixed point) — [research_notes/Distant rendering and LOD options/current_engine_state.md:39-43](research_notes/Distant%20rendering%20and%20LOD%20options/current_engine_state.md)
- Server tick 20 Hz (`net::TICK_HZ`); world time = tick / 20 s; player and rigid-body physics `DT` 1/60 s — [crates/engine/src/net.rs:12](crates/engine/src/net.rs); [crates/engine/src/phys.rs:45](crates/engine/src/phys.rs); [crates/engine/src/rigid.rs:24](crates/engine/src/rigid.rs); [bodies-and-orbits.md:468](docs/decisions/bodies-and-orbits.md)
- Fragment (ADR 0357, merged): `bodies::Fragment { name, from: u16, size, orbit: (f64,f64) }`, row = parent's row with own name/size/orbit, a moon of `from`, generated from the seed (no bake/map), airless; `check` requires a rocky parent, `size` 1..1e4 (home radius over its own), orbit 0..1000 parent radii, room under `MAX` — [crates/engine/src/bodies.rs:295-325, 344-346](crates/engine/src/bodies.rs)
- `World::add_fragment` builds the body with `make_body`, refuses one whose `radius*1.5 > soi`, grows every per-body list (rows, lazy, gases, ore ledger) — [frames.rs:185-208](crates/engine/src/world/frames.rs)
- Saves v23 carry fragments; `ToClient::Fragment` announces one; `/fragment [size]` makes one 3 radii out — [bodies-and-orbits.md:226-244](docs/decisions/bodies-and-orbits.md)
- **Step 3 (uncommitted, ADR 0358 draft):** `bodies::Free { t, p, v: DVec3, base: DQuat, angle, spin }` relative to the parent's centre in inertial axes, spin only about own +z — [destroyer wt crates/engine/src/bodies.rs:326-344](.claude/worktrees/destroyer/crates/engine/src/bodies.rs)
- `start_free` seeds the state from the analytic circle (same speed and spin, no jump) — [destroyer wt frames.rs:215](.claude/worktrees/destroyer/crates/engine/src/world/frames.rs)
- `step_free(dt)`: velocity Verlet (kick-drift-kick), `n = max(ceil(|dt|), 8)` substeps (so 8 substeps of 6.25 ms per 50 ms tick); acceleration relative to parent: `-G(M_P+m)p/|p|^3` plus for every other body j (rows by analytic pose, free bodies by state) and the sun the indirect tidal term `G m_j((r_j-r)/|r_j-r|^3 - (r_j-r_P)/|r_j-r_P|^3)`; G = `big_g()` = the one real-gravity constant; masses from `interior.mass` — [destroyer wt frames.rs:256-340](.claude/worktrees/destroyer/crates/engine/src/world/frames.rs)
- Jumps over `JUMP_S` = 3600 s (a `/time` set, a client's first frame) use two-body `kepler` per piece instead; pieces then neither pull nor touch each other (marked shortcut) — [destroyer wt frames.rs:250-264](.claude/worktrees/destroyer/crates/engine/src/world/frames.rs)
- `kepler(p, v, mu, dt)`: universal-variable propagation (Curtis algorithm 3.4, Stumpff functions, bracketed Newton/bisection, whole orbits removed from dt on ellipses) — [destroyer wt frames.rs:742+](.claude/worktrees/destroyer/crates/engine/src/world/frames.rs)
- `pose` of a free body: at state time the state; away from it `centre = parent_centre + kepler(p, v, mu, t - s.t).0`, `rot = base * rot_z(angle + spin*dt)`; `soi` uses the current parent distance instead of `orbit` — [destroyer wt frames.rs:475, 497-506](.claude/worktrees/destroyer/crates/engine/src/world/frames.rs)
- Sync: server `free_to(world.time)` every tick; every 20 ticks (1 s) sends `ToClient::Free(Vec<(u16, Free)>)` with **every** free state to every client, and on join after the welcome; clients and bots `set_free` then step on their own clock each frame; `net::fits` checks body exists, is free, all numbers finite — [destroyer wt crates/server/src/tick.rs:36-43](.claude/worktrees/destroyer/crates/server/src/tick.rs); [destroyer wt crates/engine/src/net.rs:269-271, 442-443](.claude/worktrees/destroyer/crates/engine/src/net.rs); ADR 0358 draft text in [destroyer wt docs/decisions/bodies-and-orbits.md](.claude/worktrees/destroyer/docs/decisions/bodies-and-orbits.md) ("Fragments move by live gravity")
- Saves v24 keep the free states after fragments (`Save::free`); v23 reads with none (fragments restart on circles); recordings from v23-or-older saves no longer read — [destroyer wt crates/server/src/save.rs:41-66](.claude/worktrees/destroyer/crates/server/src/save.rs)
- Rows' bodies (Terra, Luna, ...) stay analytic and are not pushed by pieces: "a piece heavy enough to move its parent is step 4's break" — ADR 0358 draft, "What stays out"
- Body cap 1024 (`bodies::MAX`, body index u16 in Block/Key/Shape/messages; postcard writes u16 <128 as one byte so old saves are byte-identical) — [crates/engine/src/bodies.rs:497-500](crates/engine/src/bodies.rs); [bodies-and-orbits.md:260-271](docs/decisions/bodies-and-orbits.md)

### Inferences
- Client copies are not bit-identical to the server (client steps by frame dt, server by tick dt) and are overwritten once a second; the draft says nothing about easing the correction, so a visible snap per second is possible for fast/contacting pieces.
- The 1 Hz `Free` message is the full list: about 100+ bytes per piece raw f64 (t 8 + p 24 + v 24 + quat 32 + angle/spin 16) (computed), ~100 KB/s per client at 1024 pieces.
- Momentum is not conserved between parent and pieces (parent on rails, "the parent does not move" in contact).

### Gaps
- Whether the client eases/interpolates between Free snapshots (not seen in the diff read).
- No committed version of step 3 exists; numbers may change before merge.

## 2. Terrain: heights, scars, cuts, fragment land

### Takeaway
Terrain is a heightfield over the cube-sphere (baked map in 8 m cells + noise detail, or seed noise) generated into 1 m voxel
cells on demand, with sparse voxel edits on top; layers are spaced logarithmically in radius down to a deep grid. Large
craters are analytic `Scar` offsets added to every height; step 4a adds `Cut` (a plane per body, ground clipped to it) and
`Patch` (a fragment's outer hemisphere remaps its parent's heights, relief scaled), as types and failing tests only.

### Cited Findings
- `Body::height(d)`: gas body = radius; baked = `height_at(face,i,j,...)` from the map; else `sea_r + land.over_sea` or `radius + HILLS*noise`; then `scarred(h, d)` — [crates/engine/src/world/heights.rs:531-547](crates/engine/src/world/heights.rs)
- Heights are cached as tiles per (face, level, x, y) (`HeightCache`, evicted past `HEIGHT_TILES`); `col_height` reads the tile or computes, never builds — [heights.rs:514-525](crates/engine/src/world/heights.rs); [crates/engine/src/world/mod.rs:589-593](crates/engine/src/world/mod.rs)
- Bounds: generated surface within `AMP` = 400 m of the radius; chunk edge `CS` = 32 cells; `BUILD_HEADROOM` 16 m; crust `CRUST` 64 m, deep crust `DEEP` 192 m; layers thin with depth (`r = r0 * exp(l * lnq)`), and from generation 9 (`DEEP_BODIES`) the grid continues to the core's top (~R/sqrt 2 on Terra) — [world/mod.rs:65-69, 94-121, 136-140, 297](crates/engine/src/world/mod.rs); [world/body.rs:20-23](crates/engine/src/world/body.rs)
- `Scar { dir, radius, depth, rim }`: paraboloid bowl `-depth + (depth+rim)(s/r)^2` inside r, ejecta blanket `rim*((r/s)^3 - 1/27)*27/26` to 3r, 0 beyond — [world/mod.rs:568-587](crates/engine/src/world/mod.rs)
- `add_scar` pushes the scar, decides once whether it is dry, bumps an epoch and drops all cached height tiles, plant spots and water levels; `scarred` clamps the result to `radius - AMP + 8 .. radius + AMP - 8 - TALLEST`; scars add (a second deepens a first) — [world/body.rs:415-467](crates/engine/src/world/body.rs)
- ADR 0351: crater wider than `MAX_DIAMETER` (500 m) becomes a scar (bowl a fifth as deep as wide, rim 0.036 width), chunks within 3 radii re-meshed, sent to all clients as `ToClient::Scars`, saved; scar blanket capped at a quarter of the way round "until the body breaks, stage 4b" — [docs/decisions/physics-and-destruction.md:129-162](docs/decisions/physics-and-destruction.md); cap in code [crates/server/src/commands.rs:132-134](crates/server/src/commands.rs) and `meteor_scar` (diameter min `radius*pi/2/1.5`) — [destroyer wt crates/server/src/commands.rs:186-193](.claude/worktrees/destroyer/crates/server/src/commands.rs)
- **Step 4a (uncommitted):** `Cut { dir: DVec3, depth: f64 }` = nothing beyond the plane perpendicular to `dir` at `radius - depth`; ground along d at most `(radius-depth)/d.dot(dir)`; `Cut::for_fraction(radius, kept)` bisects `x^2(3-x) = 4(1-kept)` for the cap that leaves `kept` of the ball's volume — [4a wt crates/engine/src/world/mod.rs:593-618](.claude/worktrees/agent-ae723518027f73f35/crates/engine/src/world/mod.rs)
- `Patch { dir, angle, relief }`: a fragment's outer half (d.z > 0 in its frame) maps the parent's cap of half-angle `angle` round `dir`; polar angle scaled by `angle/(pi/2)`, azimuth kept; heights over radius = parent's times `relief`; `Body` gains `cuts: RwLock<Vec<Cut>>` and `patch: Option<Box<(Arc<Body>, Patch)>>` (fragment keeps an `Arc` of its parent body) — [4a wt world/mod.rs:620-637, 481-484](.claude/worktrees/agent-ae723518027f73f35/crates/engine/src/world/mod.rs)
- 4a tests (red, functions `add_cut`, `cut_r`, `floor_r`, `with_patch` not yet implemented): cut lowers ground to the plane exactly and leaves columns outside unchanged; under the plane is broken rock (not grass/soil); a hemisphere cut makes layer 0 air deep in the planet; a parent's later cut does not move a fragment's land; fragment inner face is rock with no plants; no step over 2 m across the patch rim — [4a wt crates/engine/src/world/break_tests.rs](.claude/worktrees/agent-ae723518027f73f35/crates/engine/src/world/break_tests.rs)

### Inferences
- A cut is the scar model generalised: an analytic per-direction clamp on the heightfield; but the heightfield's `AMP` clamp and `floor_r = radius - AMP` assume relief within 400 m, while a cut goes to the centre. The test that layer 0 is air under a hemisphere cut implies the cut must bypass those clamps and that cells below layer 0 (treated as solid by rigid-body probes, ADR 0227) or interior layers must read air — a heightfield of radius-along-direction cannot represent a plane that passes near the centre without a deep grid there (the grid only reaches the core top in generation 9+).
- Collision for pieces (step 3) is sphere-vs-sphere, while the visible Terra after a cut is a sphere minus a cap and a fragment is a hemisphere of land plus a hemisphere of broken rock: piece-on-Terra contact will rest on Terra's full radius even over the cut face.
- Each fragment is a full cube-sphere `Body` with its own grid, tiles and generation; its land reads the parent through `parent_dir` per column (cost per height lookup is a parent `height` call).

### Gaps
- How the cut affects `Interior` (mass, gravity) — not present in the 4a diff; whether Terra's mass drops after a break is unspecified.
- How caves/ores/water/edits in the removed cap are handled — not in the diff.

## 3. What ADRs 0340, 0351, 0354-0358 decide, and the stage-4b plan

### Takeaway
0340 sets one impact rule for every size with literal sizes (a 10 km rock is planet-ending); stage 4a reshapes land past 500 m
craters (0351); stage 4b steps so far: 0354-0356 widen body limits (256 on GPU, 1024 in world, nearest-256 slots), 0357 runtime
fragments, 0358 (draft) live n-body; step 4a (cut + patch) is in progress; "step 4" (the break itself, air share) is still open.

### Cited Findings
- 0340: meteorites are real bodies; literal sizes (`/meteor 10000` = 10 km); land reshaped past blocks; plan stages 1 flight, 2 contact rule, 3 plume reach, 4 "land reshaped for craters past the block limit; past the body's binding energy, its surface melted or the body broken" — [physics-and-destruction.md:40-61](docs/decisions/physics-and-destruction.md)
- Energy rules today: `impact::energy` = 0.5 * 7800 * (pi/6) size^3 * speed^2; fireball 66 m x kt^0.4; cloud top 3 km x kt^0.25 — [crates/engine/src/impact.rs:32, 112-130](crates/engine/src/impact.rs)
- 0343 meteoroid flies by leapfrog under `World::gravity`, path flown backwards from the desired strike; 0345 Holsapple pi-scaling (mu 0.55, nu 0.4, K1 0.2, K2 0.75, Kr 1.1); 0346 plume speeds sqrt(gR) to v/2, past escape (nu>=2) over the whole body; 0350 Housen-Holsapple ejecta, fast ones fly by gravity, gone after 10 min — [physics-and-destruction.md:63-127](docs/decisions/physics-and-destruction.md)
- 0351 numbers: on the 4 km planet 60 m iron at 2.5 km/s -> scar 757 m across, 151 m deep, 180,000 m3 lava; `/meteor` sizes up to 100 km — [physics-and-destruction.md:141-151](docs/decisions/physics-and-destruction.md)
- 0338 destroyer: 10 km impactor scaled to body (vs Earth's 6371 km radius), iron at 20 km/s, 60 deg: 6.7 m and 355 m crater on the 4 km planet; ~455 kt on the 8 km planet — [physics-and-destruction.md:58-61, 264-271](docs/decisions/physics-and-destruction.md)
- 0354: 256 bodies, globals' body arrays 256 long (~37 KB of the 64 KiB uniform); particles/piles/debris/models by 4-bit lane (15 nearest), wind seas first 16, eclipses first 32 — [bodies-and-orbits.md:273-290](docs/decisions/bodies-and-orbits.md)
- 0355: 1024 bodies, u16 index, packed words keep body in top 12 bits — [bodies-and-orbits.md:260-271](docs/decisions/bodies-and-orbits.md)
- 0356: nearest 256 (home always) get GPU slots, sticky; bodies past them not drawn at all, not even as points — [bodies-and-orbits.md:246-258](docs/decisions/bodies-and-orbits.md); [crates/client/src/gpu.rs:141-215](crates/client/src/gpu.rs)
- 0357 shortcuts: fragment airless ("give it its share of the parent's air when the break is played, step 4"); gas body does not break; recordings from the seed replay a fragment only via `/fragment` — [bodies-and-orbits.md:240-244](docs/decisions/bodies-and-orbits.md)
- 0358 (draft): contact restitution 0, Coulomb mu 0.6, pieces never merge (a body index cannot be removed), pieces of different parents never touch; cost ~60 us/server tick with 20 fragments and 4 bodies, grows as pieces x bodies; "1024 pieces would be tens of ms" — ADR 0358 draft and [destroyer wt docs/perf-debt.md row "Fragments move by live gravity"](.claude/worktrees/destroyer/docs/perf-debt.md)
- Server code comment marks the break hook: "a strike past the body's binding energy breaks it, stage 4b" in `meteor_scar` — [destroyer wt crates/server/src/commands.rs:191-192](.claude/worktrees/destroyer/crates/server/src/commands.rs)
- No plan document for 4b exists in `docs/plans/` or `docs/design/` (grep for fragment/4b/binding found none) — repository grep

### Inferences
- The binding-energy test, the piece-count rule from energy, the size distribution, initial velocities of pieces and how Terra's mass/orbit change are not yet coded or written down; they are what external research must supply.

### Gaps
- The developer's exact wording of the 4b calls (biggest piece stays Terra, energy decides count) is in the task brief and memory, not found in an ADR yet.

## 4. Bodies today: count, G, masses, radii

### Takeaway
A new world (generation >= 7) has 5 rows: Terra (home), Luna, Mars, a gas giant ("Jupiter"), Callisto; the sun has mass but is
not a row. Under real gravity (gen >= 8) G is ~2.24e-7 (about 3,550x real) chosen so Terra pulls 19.62 m/s^2.

### Cited Findings
- Rows: Terra (`sun = 23500` Terra radii), Luna (`size 3.7`, `orbit 60` Terra radii), Mars (gen 5, 1.5 AU), gas giant (gen 6, `size 1/11` = 46.7 km radius, 5 AU, 300.7 Terra masses, 48.75 m/s^2), Callisto (gen 7, 1061 m radius, orbit 8 giant radii, 1.85 m/s^2) — [bodies-and-orbits.md:46-47, 94-99, 147-172, 363-386](docs/decisions/bodies-and-orbits.md)
- On the 4 km Terra: Luna 1150 m radius, 255 km out; sun ~435 km radius, 99.7 Mm out — [bodies-and-orbits.md:48-50](docs/decisions/bodies-and-orbits.md)
- Real gravity (ADR 0180/0181, gen 8 = `world::REAL`): `interior::constant` = 19.62 R^2 / M_terra, 2.2364e-7 m^3/(kg s^2) on the 4 km planet, scales as 1/radius with `planet=`; Terra mean 4933 kg/m3; Luna 3.60 m/s^2, mean 3340 kg/m3; sun 4.86e20 kg (307,000 Terras); Terra year 333.85 days of 1800 s; Luna sidereal month 23.71 days — [bodies-and-orbits.md:581-599](docs/decisions/bodies-and-orbits.md); [crates/engine/src/interior.rs:9, 168-173](crates/engine/src/interior.rs); [docs/decisions/vision-and-scope.md:37-40](docs/decisions/vision-and-scope.md)
- Radius from columns: `radius = n * BLOCK / sqrt(2 pi / 3)` — [world/mod.rs:109-111](crates/engine/src/world/mod.rs)
- Orbital speed on the 4 km planet 289 m/s; escape "some 390 m/s" — [physics-and-destruction.md:103-104, 118](docs/decisions/physics-and-destruction.md)
- (computed) Terra n=6144: R ~ 4245 m; M = g R^2 / G ~ 1.58e15 kg (consistent with 4933 kg/m3); gravitational binding energy 3GM^2/5R ~ 7.9e19 J (~19 Gt TNT); specific binding 0.6 g R ~ 5.0e4 J/kg; escape sqrt(2gR) ~ 408 m/s (the ADR's "some 390" is lower); Luna mass ~ 2.1e13 kg.
- (computed) An iron impactor at 20 km/s needs ~4e11 kg, ~460 m across, to carry Terra's binding energy; the destroyer (6.7 m) carries ~2.5e14 J, ~3e-6 of it; a 10 km iron impactor (~4.1e15 kg) outweighs Terra itself.

### Inferences
- Because sizes are literal, `/meteor` sizes from ~0.5 km up (allowed to 100 km) will cross the binding energy on Terra, and impactors can exceed the target's mass, so a disruption model must handle projectile/target mass ratios far above the usual small-impactor regime.

### Gaps
- `world::GENERATION` is `ISLES` (value not read here); exact current generation number not confirmed.

## 5. Contact/collision between bodies; determinism

### Takeaway
Before step 3 no body-body contact existed between celestial bodies (rails). Step 3 adds sphere-sphere positional projection
with zero restitution and Coulomb friction, same-parent only. Determinism is a core principle (fixed tick, seeded RNG, replays);
the n-body step runs on the server deterministically, clients follow.

### Cited Findings
- `settle`: overlapping same-parent pieces pushed apart along centre line by mass share; piece inside parent pushed out (parent fixed); closing speed removed; slide reduced by up to 0.6x closing impulse, against parent's turning ground (`spin x n*R_p`); friction does not change spin; O(N^2) pair loop per substep — [destroyer wt frames.rs:688-735](.claude/worktrees/destroyer/crates/engine/src/world/frames.rs)
- Rigid-body solver (ADR 0226/0227) is separate: block-grid bodies up to ~100k blocks, f64 pose, 60 Hz, deterministic, collides with the planet grid; meteoroids are not rigid bodies because the solver holds a quarter block per substep (`REST_V` 40 m/s) — [physics-and-destruction.md:9-37, 75-78, 165-187](docs/decisions/physics-and-destruction.md)
- "One deterministic tick": fixed system order, no wall clock, no unordered-map iteration, RNG by (seed, tick, place); same inputs give the same world on server, test and replay — [docs/design/fundamentals.md:94-96](docs/design/fundamentals.md)
- Replays: the server's n-body step is the authority and deterministic, "so a replay steps them the same" — ADR 0358 draft
- `World::gravity(p)` for players and objects sums every body's pull (stack array to 16 bodies, heap past), cancelling the frame parent's pull inside a moon's SOI — [frames.rs:465-508](crates/engine/src/world/frames.rs)

### Inferences
- With 1024 pieces the pair loop is ~5e5 pairs x 8 substeps x 20 ticks/s per second (computed ~8e7 checks/s) without a broadphase; `World::gravity` per moving object becomes O(bodies) with each free body's pose calling `kepler` when asked at a time other than its state's.

### Gaps
- No re-accretion (merging) and no angular-momentum exchange; no tests of a large pile settling were found in what was read.

## 6. Far-body rendering (brief)

### Takeaway
One chunk-LOD path for every distance (32^3 chunks, coarser levels, skirts); bodies under 1 px are not streamed and are drawn
as points of light; past 256 bodies only the nearest 256 get GPU slots and the rest are not drawn at all.

### Cited Findings
- Streaming a body only while >= 1 px across (drop under 0.5 px); a point handed to its disc between 1.5 and 4 px; lazy bodies load on approach on a thread — [bodies-and-orbits.md:292-346](docs/decisions/bodies-and-orbits.md)
- Points of light: brightness from `(R/d)^2 x phase x (sun distance)^2`, in the row's colour; gas giant analytic in the sky shader — [bodies-and-orbits.md:195-216](docs/decisions/bodies-and-orbits.md)
- No impostors, no whole-planet shell; planet from orbit is the same chunk octree at coarse levels — [research_notes/Distant rendering and LOD options/current_engine_state.md:28, 39](research_notes/Distant%20rendering%20and%20LOD%20options/current_engine_state.md)
- `slots_for`: sort by distance (home first), keep previous slots, hand freed slots to newcomers; shortcut comment: bodies past 256 get "no point of light either" — [crates/client/src/gpu.rs:150-185](crates/client/src/gpu.rs)

### Inferences
- A debris field of hundreds of small pieces each costs a full streamed body (roots, chunks, BLAS lanes) once over 1 px; there is no cheap instanced representation for small fragments.

### Gaps
- Cost of many simultaneously streamed fragment bodies on VRAM / quad buffer not measured (no run makes fragments: perf-debt row says "not measured").

## 7. What looks clumsy or costly in the plan

### Takeaway
The biggest risks are: n-body cost as pieces x bodies with an O(N^2) contact loop; sphere collision versus non-spherical cut
shapes; the parent on rails (no momentum conservation, Terra keeps its orbit and mass); every fragment a full voxel body; and
frame/SOI rules that break for large pieces near their parent.

### Cited Findings
- perf-debt ideas already listed: far bodies' pull once a tick not per substep; a tree/cells for piece-piece past a few hundred; fewer substeps where pull is weak — [destroyer wt docs/perf-debt.md](.claude/worktrees/destroyer/docs/perf-debt.md)
- Parent and rows' bodies not pushed by pieces; pieces never merge; pieces of different parents never touch; over `/time` jumps pieces ignore each other — ADR 0358 draft "What stays out"; [destroyer wt frames.rs:250-256](.claude/worktrees/destroyer/crates/engine/src/world/frames.rs)
- `add_fragment` refuses a fragment with `radius * 1.5 > soi`; for a home moon SOI = 0.25 x orbit (step 3: x current distance) — [frames.rs:190-196, 334-345](crates/engine/src/world/frames.rs)
- Terra "keeps n and radius, loses a planar cap" (task brief); the scar machinery invalidates all of a body's height tiles on every change — [world/body.rs:420-445](crates/engine/src/world/body.rs)
- Large crater forming already costs: 500 m crater ~42M edits; 15,000 edits a tick ~300 KB/tick to clients — [physics-and-destruction.md:272-307](docs/decisions/physics-and-destruction.md)

### Inferences
- SOI rule (computed): a piece resting on Terra at distance R_T + r needs 1.5 r < 0.25 (R_T + r), i.e. r < ~0.2 R_T (~850 m on the 4 km planet); larger pieces near their parent would be refused at creation or, once moving, have a frame smaller than themselves. The "biggest piece stays Terra" call plus "many pieces of up to ~half mass" conflicts with this rule.
- Pieces are all moons of the parent (Terra); if Terra is broken roughly in half, the "parent" of the second-largest piece still has full mass in `interior` and an analytic orbit, so the n-body is a test-particle problem around an unchanged Terra rather than a mutual two-body settle.
- Restitution 0 + friction 0.6 + no spin coupling settles quickly but gives no rubble-pile re-accretion, no tumbling, and no torque from off-centre contacts.
- Sending all states every second is simple but grows linearly to ~100 KB/s/client at 1024 pieces; a delta/sleep scheme (resting pieces) is not present.
- Each fragment holds an `Arc` of its parent `Body` (4a `Patch`), so the parent's map/tiles stay alive and every fragment height lookup goes through the parent's heightfield.

### Gaps
- No measured numbers yet for a real break (no run makes fragments); the costs above for 1024 pieces are extrapolations from the perf-debt row.
