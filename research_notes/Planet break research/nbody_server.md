# Server-authoritative n-body gravity for up to 1024 bodies

Scope: a Rust authoritative server integrating up to ~1024 fragment bodies (10 m to 4 km, scaled-up G) plus Sun and Luna, players standing on bodies, state synced to clients. Plan under review: velocity Verlet, Kepler propagation for far poses, inelastic contact with Coulomb friction, `ToClient::Free` sync every second.

Note on method: 16 tool calls; several primary PDFs (WHFast full text, Richardson 2009 rigid aggregates) could not be read in full, so their details are listed under Gaps. Numbers marked "inference" are my own arithmetic from cited figures, not measurements.

## Integrators: leapfrog/Verlet vs Wisdom-Holman/WHFast, IAS15, MERCURIUS, fixed vs adaptive steps

### Takeaway
For a disrupted, colliding, self-gravitating rubble system the established tool (pkdgrav, the reference rubble-pile code) uses plain second-order leapfrog with a fixed step; Wisdom-Holman/WHFast only pays when one dominant central mass exists, and hybrids (MERCURIUS) exist precisely to switch WH off near encounters. Keep velocity Verlet (kick-drift-kick, fixed step) for the fragment swarm; reserve Kepler/WH-style splitting for Sun/Luna/Terra-dominated orbits.

### Cited Findings
- pkdgrav's granular/collision work uses a second-order leapfrog integrator with tree neighbour search; energy stayed constant to better than 1 part in 10^4 in a test — [Richardson et al., hard-sphere DEM in pkdgrav (arXiv 1306.2528)](https://ar5iv.labs.arxiv.org/html/1306.2528)
- pkdgrav predicts collision times by extrapolating trajectories at the start of each step, so collisions inside a step are not missed — [arXiv 1306.2528](https://ar5iv.labs.arxiv.org/html/1306.2528)
- MERCURIUS is a hybrid symplectic integrator after Chambers' MERCURY: "uses WHFast for long term integrations but switches over smoothly to IAS15 for close encounters"; the switch radius per particle is by default 3 Hill radii (`r_crit_hill`=3); if the switching function always returns 1 it reduces to plain Wisdom-Holman — [REBOUND docs: MERCURIUS](https://rebound.hanno-rein.de/integrators/mercurius/)
- MERCURIUS `safe_mode=1` (default) re-synchronises coordinates every step; `safe_mode=0` is faster but you must synchronise yourself before reading/modifying particles — [REBOUND docs: MERCURIUS](https://rebound.hanno-rein.de/integrators/mercurius/)
- IAS15 is a 15th-order, non-symplectic, adaptive-step integrator reaching machine precision (~16 digits) in most cases; it is REBOUND's default; epsilon default 1e-9; "Turning off adaptive time-stepping is rarely useful"; `min_dt` can floor the step "if the adaptive timestep becomes excessively small, for example during close encounters", with a warning to check results still make physical sense — [REBOUND docs: IAS15](https://rebound.hanno-rein.de/integrators/ias15/)
- WHFast (Rein & Tamayo 2015) is "significantly faster and conserves energy better than all other Wisdom-Holman integrators tested", uses Jacobi coordinates with a stabilised Kepler solver, removes the linear secular energy drift (error follows Brouwer's law), and has symplectic correctors up to order 11 — [Rein & Tamayo 2015, arXiv 1506.01084](https://arxiv.org/abs/1506.01084)
- REBOUND lists IAS15, WHFAST, WHFAST512, LEAPFROG, JANUS, MERCURIUS, SABA, BS, TRACE, SEI, EOS as built-in integrators and allows custom integrators since v5 — [REBOUND integrators index](https://rebound.hanno-rein.de/integrators/)

### Inferences
- Wisdom-Holman splits H = Kepler(dominant mass) + interaction; its advantage vanishes when no single body dominates. Right after a break the swarm's own mutual gravity and contacts dominate locally, so WH would spend its time in the "close encounter" branch anyway. Leapfrog/velocity Verlet (what pkdgrav uses for exactly this regime) is the right default.
- Adaptive per-step dt breaks symplecticity (and determinism of the tick grid). Prefer a fixed server tick for the swarm; if close pairs need finer steps, sub-step only those pairs/islands (block time steps in powers of two of the tick), keeping the global step fixed. This mirrors the MERCURIUS idea (switch integrator inside a radius) without IAS15's cost.
- IAS15 is overkill for a game (15th order, machine precision, many force evaluations per step); worth using only offline as a reference to test the game integrator against (principle "keep the slow path as the test reference").
- Yoshida 4th order costs ~3 force evaluations per step for 4th-order accuracy; with contacts every step dominating error, 4th order buys little. I found no source specifically recommending it for collisional rubble.
- Kepler propagation for far poses: sound for bodies whose motion is dominated by one primary (Sun, Luna, a far fragment around Terra). Use it as a "rails" mode (KSP-style) only once a body's perturbation from others falls below a threshold; re-enter n-body when it approaches anything.

### Gaps
- REBOUND's explicit written advice for "disrupted system with collisions" (e.g. TRACE page, or the collisions docs page) was not fetched; I could not confirm whether they recommend leapfrog/MERCURIUS/TRACE for that case.
- WHFast speed numbers (ns per step) and timestep-vs-period guidance: only the abstract was available.
- No source read on Yoshida-4 or RESPA in this context.

## Force computation: direct O(N^2) at N=1024, Barnes-Hut/FMM crossover, parallelism, update rate

### Takeaway
At N=1024 direct summation is cheap enough: roughly 0.5M pairs per evaluation, on the order of 1-2 ms on one f64 SIMD core, well under a Barnes-Hut crossover that published measurements put around N≈700-10^4. Do direct pairwise with Newton's third law; a tree is not worth it at this N.

### Cited Findings
- Phantom-GRAPE (SIMD x86 kernel) reached 2x10^9 Newtonian interactions per second per core (75 GFLOPS counting 38 ops/interaction); 6x faster than no-SIMD and 2x faster than SSE — [Tanikawa et al. 2012, Phantom-GRAPE (arXiv 1203.4037)](https://arxiv.org/pdf/1203.4037)
- An AVX direct N-body code reached about 20 GFLOPS per core in double precision — [Nitadori et al. 2011 (via search summary of ar5iv 1104.2700)](https://ar5iv.labs.arxiv.org/html/1104.2700)
- A hand-optimised AVX-512 direct N-body kernel gave ~340% single-core speed-up over the compiler-vectorised version — [Pedregosa-Gutierrez & Dempsey 2021 (arXiv 2106.11143)](https://arxiv.org/pdf/2106.11143)
- GPU Barnes-Hut for asteroid aggregation was slower than direct N^2 below about N≈700 because of tree build cost, about 2x faster at N=1000, >10x faster at N=10^4 — [arXiv 1912.04197](https://arxiv.org/pdf/1912.04197)
- On GRAPE-5 hardware, the tree beat direct summation only for N >= 10^4 — [GRAPE-5 (astro-ph/9909116)](https://arxiv.org/pdf/astro-ph/9909116)
- A tutorial table claims direct 1 ms vs Barnes-Hut 0.1 ms at N=1000 (no methodology given; treat as illustrative) — [bhut docs](https://maroba.github.io/bhut/theory/complexity)
- pkdgrav uses a parallel tree for gravity and collision neighbour search — [arXiv 1306.2528](https://ar5iv.labs.arxiv.org/html/1306.2528)

### Inferences
- Pair count: 1024*1023/2 = 523,776 unique pairs. At 20 GFLOPS f64/core and ~38 flops/interaction that is ~0.5x10^9 interactions/s/core, so ~1 ms per force evaluation with symmetric pairs (~2 ms one-sided). At a 20-30 Hz server tick that is ~2-6% of one core; at 60 Hz ~6-12%. A plain scalar Rust loop is likely 3-6x slower (per the Phantom-GRAPE SIMD ratios): ~3-6 ms, still acceptable at 20 Hz but worth SIMD/structure-of-arrays later (perf-debt row, not now, per ADR 0096).
- Barnes-Hut at N=1024 is around or below break-even on published numbers and costs a tree rebuild each step plus accuracy loss; skip it. FMM even more so.
- Rayon: parallelise over i (each thread computes full row, one-sided, no third-law sharing) to keep each body's sum in a fixed order -> deterministic regardless of thread count. That doubles flops but removes reduction-order nondeterminism. With 1024 bodies a row is ~1 µs, so chunking by 64 rows is reasonable.
- Multi-rate (RESPA-like): far-field force from distant big masses changes slowly; one can update far pairs every k ticks and near pairs every tick. Given the ~1 ms cost, not needed at N=1024; consider only if N or tick rate grows. Sleeping islands (below) cut more.
- Sun and Luna as 2 extra "heavy" bodies add only 2N pairs; integrate them on the same Verlet step, or on rails if their mutual perturbation from fragments is negligible (by mass it is).

### Gaps
- No measured Rust f64 numbers found; a 15-minute microbenchmark on the dev box (5600X, AVX2, no AVX-512) is the real answer.
- No pkdgrav per-step timing at N~1000 found.

## Hierarchy, merging, sleeping: when rubble becomes "central body + satellites"

### Takeaway
The rubble-pile literature started with perfect merging (fragments become bigger spheres) and moved to rigid aggregates (stick on contact, keep shape and spin) because merging lost shape/spin. For a game, weld settled contacting fragments into rigid compounds (one body, one gravity source, players keep standing on them) and put islands to sleep like Box2D; this collapses N quickly after the break.

### Cited Findings
- Older pkdgrav reaccumulation used perfect sticking: reaccreting particles became larger spheres, matching size ratios but losing shape/spin information — [Richardson, Paris talk slides (cas.cz)](https://www.asu.cas.cz/~asteroid/paris/material/richardson.pdf)
- A rigid-body aggregate approximation was added to pkdgrav for the reaccumulation phase: fragments stick on contact and may optionally bounce or fragment, preserving irregular shapes — [Michel & Richardson 2013, A&A 554, L1](https://www.aanda.org/10.1051/0004-6361/201321657) ; [reprint](https://www.astro.umd.edu/~dcr/reprints/michel_aa554,L1.pdf)
- Fragments larger than a few hundred metres usually reaccumulate into aggregates through mutual gravity; final shapes depend on aggregate strength and bounce coefficients — [Michel & Richardson 2013](https://www.aanda.org/10.1051/0004-6361/201321657)
- Box2D v3: islands are connected components of bodies and constraints; "Sleeping must be done per island, not per body"; each body has a sleep timer reset above a velocity threshold, the island sleeps when its smallest timer exceeds time-to-sleep; waking propagates through touching bodies in the same step — [Catto, Simulation Islands](https://box2d.org/posts/2023/10/simulation-islands/)
- Box2D chose persistent islands (serial union-find merges, deferred DFS splits, at most one split per step) over parallel union-find because CAS-based merging makes constraint order non-deterministic; persistent islands are about an order of magnitude faster than DFS rebuilds (pyramid test 0.69 ms -> 0.01 ms average) — [Catto, Simulation Islands](https://box2d.org/posts/2023/10/simulation-islands/)
- MERCURIUS switches regimes inside ~3 Hill radii — a usable "is this a satellite of that body" radius — [REBOUND docs: MERCURIUS](https://rebound.hanno-rein.de/integrators/mercurius/)

### Inferences
- Weld rule (suggestion): two bodies in contact whose relative speed stays below a fraction of their mutual escape speed for T seconds become one compound (sum mass, combined centre of mass, combined inertia tensor; momentum and angular momentum conserved exactly). This is the rigid-aggregate model in game form and is a decision for the developer (it changes what pieces exist).
- Sleeping in gravity is different from Box2D: a resting pile still falls in the system's field. Sleep therefore means "integrate the island as one rigid body" (or one Kepler orbit) rather than "freeze". Compound welding gives that for free.
- Hierarchy: once one body dominates (largest piece = Terra per the 2026-12-02 call), bodies inside its Hill sphere and far from others can be put on Kepler rails around it (Jacobi-style: Terra around Sun, fragment around Terra) and returned to n-body when within ~3 Hill radii of another body or touching. This is patched conics with a re-entry test, cheap and deterministic.

### Gaps
- Exact pkdgrav merge criteria (speed thresholds vs escape speed, `v_max`-style parameters) from Richardson et al. 2009 could not be read (PDF unreadable).
- No numbers on how quickly N falls after a disruption in reaccumulation runs.

## Contact between rubble: soft-sphere DEM vs hard-sphere, resting contact cheaply

### Takeaway
Hard-sphere (instantaneous impulses with restitution) suits dilute collisions; soft-sphere DEM (spring-dashpot overlap, contacts lasting many steps) suits dense resting piles but needs microsecond-scale steps for real stiffness. A game wants neither fully: use impulse contacts (restitution + Coulomb friction, i.e. the Box2D/Rapier style solver) for bodies, and weld/sleep resting pairs so stiff resting contact never has to be integrated.

### Cited Findings
- Schwartz, Richardson & Michel 2012 implemented soft-sphere DEM in pkdgrav (Granular Matter 14, 363-380), validated on cylindrical hopper flows; particles interpenetrate slightly as a proxy for deformation, with a spring-dashpot contact whose force depends on overlap and contact history and lasts many steps — [Springer, Granular Matter](https://link.springer.com/article/10.1007/s10035-012-0346-z) ; [Schwartz 2013 thesis](https://www.astro.umd.edu/people/Theses/2013Schwartz.pdf)
- Hard-sphere pkdgrav: normal restitution εn in [0,1] (0 sticking, 1 perfect bounce), tangential εt in [-1,1]; post-collision relative velocity u' = -εn·u_n + εt·u_t — [arXiv 1306.2528](https://ar5iv.labs.arxiv.org/html/1306.2528)
- Hard-sphere suits dilute flows with near-instantaneous two-body collisions; in dense flows with long-lived many-body contacts its assumptions may fail and soft-sphere is more suitable; agreement with experiment was weakest at low Froude number — [arXiv 1306.2528](https://ar5iv.labs.arxiv.org/html/1306.2528)
- Hard-sphere pkdgrav handled round-off overlaps by allowing zero or negative collision times; tumbler tests ran fixed steps of ~1-5 µs and each run took about a day — [arXiv 1306.2528](https://ar5iv.labs.arxiv.org/html/1306.2528)
- Rolling friction is not part of the hard-sphere pkdgrav model (only tangential restitution) — [arXiv 1306.2528](https://ar5iv.labs.arxiv.org/html/1306.2528)
- A later paper models particle shape effects on rubble-pile dynamics efficiently (shape matters for angle of repose / packing) — [arXiv 2311.11322](https://arxiv.org/pdf/2311.11322)

### Inferences
- The µs-scale steps of scientific DEM are impossible in a game tick; stiffness must be replaced by position-level correction (impulses plus Baumgarte/split-impulse penetration fix), which is what game engines do.
- For 10 m-4 km spheres, contact resolution between a handful of touching pairs is cheap; the risk is jitter of resting contact under gravity. Fix order: (1) restitution to 0 below a small approach speed, (2) Coulomb friction with static/kinetic split, (3) weld after resting T seconds. Rolling resistance can be a simple angular damping on contacting pairs.
- Contacts are local, so broad-phase needs only a sorted sweep or uniform grid over 1024 spheres (~µs); no tree needed.

### Gaps
- No game-engine source fetched comparing impulse solvers with DEM for gravity-bound piles.
- No measured cost of SSDEM per contact.

## Determinism: f64 across x86 in Rust, fixed point, does it matter

### Takeaway
Basic f64 +,-,*,/,sqrt are bit-identical on x86_64 in Rust; risks are FMA (`mul_add`), libm transcendentals, and thread reduction order. Since the server is authoritative and sends state, exact cross-machine determinism is only needed for replays/tests on the same binary, which Rust already gives if summation order is fixed.

### Cited Findings
- IEEE 754 guarantees +, -, *, /, sqrt give the same bits on Rust's targets; 32-bit x87 builds and fast-math are outside this — [bitrep crate docs](https://docs.rs/crate/bitrep/0.1.0)
- Rust std float functions use platform libm implementations; ln_1p differed between Linux and macOS — [Rust forum: ln_1p platform behaviour](https://users.rust-lang.org/t/f64-ln-1p-platform-specific-behavior/77113)
- Rust does not support changed rounding modes or floating-point control bits — [Rust RFC 3514 float semantics](https://rust-lang.github.io/rfcs/3514-float-semantics.html)
- Box2D achieved cross-platform determinism with floats: no fast-math ("never use this setting"), FMA disabled (`-ffp-contract=off`), its own sin/cos/atan2 because atan2f differed between platforms; sqrt is deterministic (one SSE instruction); multithreaded order fixed by per-thread bit arrays merged with OR — [Catto, Determinism](https://box2d.org/posts/2024/08/determinism/)
- "As long as you stick to a single compiler, and a single CPU instruction set, it is possible to make floating point fully deterministic" — [Gaffer On Games, Floating Point Determinism](https://gafferongames.com/post/floating_point_determinism)
- State synchronization does not need perfect determinism, since state updates correct drift — [Gaffer On Games, State Synchronization](https://gafferongames.com/post/state_synchronization/)
- KSP's physics used 32-bit floats; Krakensbane recentres the frame on the active vessel to keep it near origin and nearly at rest, which reduced but did not remove phantom forces — [KSP API: Krakensbane](https://www.kerbalspaceprogram.com/ksp/api/class_krakensbane.html) ; [KSP API: FloatingOrigin](https://www.kerbalspaceprogram.com/ksp/api/class_floating_origin.html) ; [KSP wiki: Kraken Drive](https://wiki.kerbalspaceprogram.com/wiki/Kraken_Drive)

### Inferences
- Precision: f64 has 53 bits; at 10^9 m from the Sun the ulp is ~1.2e-7 m, at 10^6 m (planet scale) ~1e-10 m. f64 absolute positions are enough server-side for this game's scales; fixed-point i64 mm is not needed for precision, only if cross-architecture bit-determinism (ARM clients, etc.) were required.
- Do: no `mul_add` in the sim (or only with a software fallback), own or fixed-iteration trig if the sim uses it, one-sided per-row force sums in fixed index order under rayon, no `f64::sum` over parallel iterators. Then replays (`technoape-server replay=`) stay exact on the same build. Kahan summation helps accuracy of 1024-term sums but is not needed for determinism.
- Kepler propagation uses sin/cos/atan2 and an iterative solver: give it a fixed iteration count and the same libm (server-only use) to keep it deterministic.

### Gaps
- No source measuring whether Rust/LLVM ever contracts a*b+c into FMA without `mul_add` under `target-cpu=native`; a quick check of the emitted asm on the release profile would settle it (rustc does not enable fp-contract by default, per the bitrep/forum discussion, but I did not find an authoritative statement).

## Network sync: snapshots vs lockstep vs orbital elements, dead reckoning, priority

### Takeaway
Use state synchronisation with extrapolation (send position+velocity, client integrates the same gravity), a priority accumulator by relevance, an "at rest/welded/on rails" flag, and error-bounded sends; send orbital elements only for bodies on Kepler rails. A fixed 1 s `Free` snapshot is fine as the floor but nearby moving bodies (especially the one a player stands on) need much more frequent updates.

### Cited Findings
- Gaffer's state sync: priority accumulator per object (example: player cube 1,000,000, interacting cubes 100, resting cubes 1), up to 64 updates per packet out of 901 cubes, 256 kbit/s budget vs ~18 Mbit/s for the snapshot interpolation demo — [Gaffer On Games, State Synchronization](https://gafferongames.com/post/state_synchronization/)
- At-rest flag replaces two zero velocity vectors; velocities are sent for moving objects because extrapolation needs them — [Gaffer On Games, State Synchronization](https://gafferongames.com/post/state_synchronization/)
- Both sides quantise state before each step so extrapolations match; precision 4096 values per metre, quaternions 15 bits smallest-three — [Gaffer On Games, State Synchronization](https://gafferongames.com/post/state_synchronization/)
- Corrections are not applied to the simulation directly; position/orientation error offsets decay at render time (blend ~0.95 for errors <=25 cm, ~0.85 for >=1 m); a 4-5 frame jitter buffer avoids pops — [Gaffer On Games, State Synchronization](https://gafferongames.com/post/state_synchronization/)
- Delta compression against acked baselines saves roughly another order of magnitude but needs acks — [Gaffer On Games, State Synchronization](https://gafferongames.com/post/state_synchronization/)
- Deterministic lockstep sends only input and needs exact determinism, stalling when input is missing — [Gaffer On Games, State Synchronization](https://gafferongames.com/post/state_synchronization/)
- Luna Multiplayer (KSP) added interpolation of vessel states; a developer describes applying orbit state vectors only when vessels are packed (on rails) — [LMP forum thread](https://forum.kerbalspaceprogram.com/topic/168271-110-luna-multiplayer-lmp-beta) (forum; community source)
- A different KSP multiplayer fork reported position packets roughly every 30 ms (not LMP) — [KSP forum, update vessel position every frame](https://forum.kerbalspaceprogram.com/topic/152217-update-vessel-position-at-every-frame) (forum)

### Inferences
- The client can run the same Verlet + gravity locally between updates for all bodies (1024 bodies is ~1 ms/eval, client can afford it or a reduced version), so a state (pos, vel, orientation, spin) every second extrapolates well for far bodies in free fall. Contacts and welds are the discontinuities: send an immediate update on any contact/weld/split event.
- Error-bounded sends: the server runs the client's extrapolator per body (cheap, deterministic since both use the same quantised start state) and sends when predicted error exceeds e.g. a few cm for bodies near a player, metres for far ones. This is dead reckoning; combined with the priority accumulator it fits any bandwidth.
- Orbital elements are equivalent to (pos, vel) at an epoch; sending pos/vel + epoch tick is simpler and works for both rails and n-body. Elements only matter for display (orbit lines).
- Quantise positions relative to a reference (the body's parent or a sector) rather than absolute f64 to keep packets small; with ~1024 bodies x ~40 bytes, a full snapshot is ~40 KB, so 1 Hz full state is ~320 kbit/s per client — near Gaffer's whole example budget; deltas/relevance are needed past a few hundred moving bodies (inference).

### Gaps
- No primary documentation found for how Space Engineers, Elite, Eve Online, Starbase or Kitten Space Agency sync orbits; LMP's default update interval was not found (forum results only).

## Floating origin / precision for players on moving bodies

### Takeaway
Keep the server in f64 absolute (or parent-relative) coordinates; give each player a position in the frame of the body they stand on, and render client-side relative to the camera (floating origin), as KSP's Krakensbane does for a moving frame.

### Cited Findings
- KSP's physics and rendering were 32-bit; floating origin shifts everything, Krakensbane makes the frame move with the active vessel; it reduced but did not eliminate errors — [KSP API: Krakensbane](https://www.kerbalspaceprogram.com/ksp/api/class_krakensbane.html) ; [KSP wiki: Kraken Drive](https://wiki.kerbalspaceprogram.com/wiki/Kraken_Drive) ; [KSP dev diary: collisions](https://kerbalspaceprogram.com/news/dev-diaries-developer-insights-10-collisions)

### Inferences
- A player standing on a fragment should be simulated in that fragment's body frame (local block coordinates, already the engine's model for Terra); the fragment's pose comes from the n-body state. This avoids sending player positions in a fast-moving inertial frame and makes small fragment-pose corrections not shake the player relative to the ground: apply the client's pose correction smoothing to the body, and the player follows it.
- Inertial (non-rotating, accelerating) frame effects for a player on a fragment: the fragment's own gravity plus tidal terms from others; for a free-falling fragment the external uniform field cancels (equivalence principle), so only local gravity and tides matter — cheap to compute.

### Gaps
- No primary source fetched on floating origin in other space games beyond KSP.
