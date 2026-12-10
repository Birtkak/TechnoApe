# Benchmarks

The shared benchmark of `docs/plans/roadmap.md`, measured as ADR 0004 says. Newest first.
Run it: `bash tools/bench.sh`, then `python -I tools/summarize.py`.

## 2026-12-10: the light texels' table and the models' depth pass (ADR 0433)

The developer's F9 views of 2026-12-09 (8 km planet, seed 848626200, his save, 2560 x 1440, his settings), quick runs
under `slot.sh measure`, ms. Before: main 1ceeca95, play build. After: play and release builds of the branch.

| View | before p50 / p99 / max (GPU, gbuffer) | after, play | after, release (GPU, gbuffer) |
|---|---|---|---|
| 18-53-56, forest, no lamp | 8.85 / 9.59 / 10.18 (8.7, 5.0) | 9.18 / 9.95 / 10.19 | 9.05 / 9.83 / 10.34 (8.96, 5.20) |
| 18-58-05, base | 12.15 / 14.60 / 14.80 | 9.95 / 10.72 / 11.13 | 10.31 / 12.78 / 13.29 (10.24, 3.43) |
| 19-03-28, base | 11.29 / 13.55 / 13.96 | 10.07 / 12.37 / 12.78 | 10.41 / 36.06 / 48.30 (one stall; 9.94, 2.91) |
| 19-17-13, three torches | 20.27 / 22.24 / 23.84 (20.2, 11.4) | 14.03 / 16.37 / 16.96 | 14.25 / 16.58 / 17.09 (14.20, 5.28) |
| 19-17-37, three torches | 21.07 / 23.02 / 23.56 | 14.25 / 16.80 / 17.08 | 14.56 / 16.71 / 17.47 (14.43, 4.98) |

The gate's runs at 1080p (quick, gen=23), release, after: stand 4.64 / 12.61 / 21.71, fly 4.62 / 175.9 / 219.3 (a stream
stall early in the run; GPU p50 4.49), sim 5.27 / 7.15 / 7.79, orbit 1.43 / 12.79 / 45.57. Every run's frames are
GPU-bound (GPU p50 within 0.3 ms of the frame's), the frame thread's own work 1-3.7 ms.

## 2026-12-10: an optimisation batch on a new world, the LOD fill and the particles

Main at 2ef10165, the `play` build, every timed run under `slot.sh measure`, one run each.

**A new world** (the title's Create world): the maps of all bodies side by side (`a_new_worlds_bake`), then
Terra's caves walked once (kept in `saves/bakes/caves-*.bin` after), then the load.

| planet | maps | of it Terra's climate year | Terra's caves (first load only) | the rest of the load |
|---|---|---|---|---|
| 4 km (6144), seed 4243 | 32.3 s | 13.4 s | not timed | - |
| 8 km (12288), seed 4242 | 77.4 s (in the game; 78.0 s as the test) | 45.1 s (37.6 as the test) | 15.6 s | 2.2 s maps read, 1.1 ore ledger, 0.8 weather, 3.2 to the first frame |

The 49 s and 267 s of CLAUDE.md are old: the bake is already 32 s and 78 s. Of the 8 km world's 98 s, the
climate year is 46 % and the caves 16 %. The year is 44,000 steps of the air on 13,824 columns, 1.28 ms a step on
the pool (8.4 ms on one thread, so the pool already gives 6.5 times), its sweeps on one thread: the column winds
2.0 ms, the carry 2.4, the lift and rain with the sun 2.5, the edges 0.95, the give caps 0.5. Nothing was cut: every
sweep is the same float operations as its reference to the bit. The caves are 86 s of work on one thread for 15 s
on the pool (karst cave and rock shelter faces up to 7.9 and 10.1 s each): the pool is full, so finding the
hillside and sea caves' feet on the pool (tried: the slowest face 10.1 -> 5.3 s) left the walk at 15-17 s and was
dropped. The cost is the ground's height asked at fractional points (`Body::ground_r`, up to 15 a step of a start).

**LOD fill** (`stream_log=1`): no regression found. Every run filled with no visible chunk missing and no time drawn
too coarse (`coarse_slow_s` 0.00), with the developer's settings (2560 x 1440, detail 4, render scale 77 %):

| run | loaded in | the stream's backlog gone | frame p99 | CPU p50 / GPU p50 |
|---|---|---|---|---|
| `run=play` 8 km, seed 4242, spawn | 3.93 s | 4.3 s | - | 8.7 / 8.9 ms |
| `run=stand eye=150` over the developer's forest (bug 2026-12-08_21-04-14's place, seed 686131100) | 3.43 s | - | 10.4 ms | 9.3 / 9.5 ms |
| the same `eye=400` | 3.15 s | - | 9.6 ms | 8.5 / 8.6 ms |
| `run=fly` there, full length | 3.42 s | backlog under 125 chunks through the flight | 11.6 ms (max 27.3) | 7.5 / 7.4 ms |

**Particles** (`run=fx quick=1`, the 8 km planet, 1920 x 1080):

| pool | frame thread `fx` p50 / p99 before | after | GPU `fx` p50 |
|---|---|---|---|
| normal, fx_n 4096 | 0.52 / 0.71 ms | 0.30 / 0.43 ms | 0.17 ms |
| many, fx_n 16384 | 2.17 / 3.05 ms | 1.51 / 2.12 ms | 0.60 -> 0.58 ms |

The step was the lying chips' fine cells rebuilt every step (1.1-1.3 ms of 1.7 with 12,000 chips lying), hashed by
SipHash; a word-at-a-time FxHash makes it 0.7-0.8 (b2248a9a). Filmstrips before and after read the same.

## 2026-11-28: the bake made faster, its map unchanged to the bit

The `play` build, `BAKE_LAPS=1`, one bake each before and after, seed 1337. The PC was shared, so this was
run with `slot.sh measure`. The air holds each cell's basis and each edge's width over length, so they are
not computed again on every step. Its write-backs and totals run in parallel, zip by zip. Erosion's sea-floor
pass and its maximum run in parallel too. Ground water's links are built once, not on every sweep, and its
residual is a parallel maximum. Nothing changes order, so the bytes are the same:
`bake_same_as_kept` compares them with the kept map (768).

| planet | before | after | stages that changed |
|---|---|---|---|
| 8 km (12288) | 191.7 s | 172.1 s | climate 100.1 → 83.1 s, ground water 7.7 → 3.9 s |
| small (768) | 19.1 s | 11.6 s | ground water 12.6 → 5.2 s |

Erosion is left as it was (18.5 + 47.3 s on the 8 km planet). Most of that time is `drain`, about 0.8 s an
iteration, which floods the largest continent on one thread. To make it faster, the map would have to change:
fewer iterations, or a drainage kept from one iteration to the next. The climate year could also take fewer,
longer steps.

## 2026-11-12: the live air grid and the bake's year (ADR 0060, W3)

Reference machine, release build, `out/.lock` held; the 4 km planet, seed 1337.

| what | number | before |
|---|---|---|
| bake, 8 of 12 threads | **35.9 s** (the air runs 10 days and a year of 10 s steps) | 25.0 s |
| map file | 19.2 MB (climate and air state +1.3 MB) | 17.8 MB |
| live air job on its worker, all threads (`technoape-server` line, `air.job_ms`) | **1.4 ms** every 10 s of world time (one step) | - |
| that as CPU a tick, 1 thread (`prototypes/air` `mode=tick`: 4.43 ms a step) | **0.022 ms** of 0.5 target | - |
| the server's own thread: handing a job over and taking it back | under 10 us (thread start, channel) | - |
| `stand` quick, p99 / max ms (reruns) | 2.36 / 2.58, 2.34 / 3.10 | 2.69 / 3.03 |
| `fly` quick, p99 / max ms (reruns) | 3.68 / 5.97, 4.00 / 6.36 | 4.01 / 4.92 |
| `sim` quick, tick p99 ms (baseline 1.41) | 1.74, 1.28 (one first run 4.95) | 1.88 |
| soak, 50 bots, 1 min, seed 1 | `eca98f7116931379` twice | |
| **seasons through the air** (tilt 25, moving bands): a step of Terra's grid, 1 / 12 threads | 5.7-6.2 / 1.5-1.8 ms; the sunlight balance 0.39 and the bands 0.43 ms of it on 1 thread | about 0.8 ms less |
| that as CPU a tick, 1 thread | **+0.004 ms** | |
| Terra's bake in the rain check (all threads, test build) | 62.4 s (18 warm-up days, was 10 held) | 48.9 s |
| the gate after it: soak and replay | `552a8a6d9eb0e7a2`, 180 checks agree; stand p99 2.79, fly 6.00, sim 3.36 ms | |

The full gate (`tools/check.sh`) passed tests, soak and replay (`b774f156722fc5ac`, 180 checks agree); its
`stand` and `fly` each had one frame of 35 to 38 ms while its soak ran beside them, none on reruns alone. A
quick `sim` is 150 ticks, under the 200 of one air step, so its tick does not include a job.

## 2026-11-11: the bake in the engine (ADR 0043, biomes and still plants)

Reference machine, release build, `quick=1`, `out/.lock` held; the 4 km planet baked from seed 1337 (25.0 s on
8 of 12 threads, once, then loaded from its 17.7 MB file).

| run | frame p99 ms | max ms | GPU p50 ms (baseline) | job µs (baseline) | RAM MB | VRAM MB | tick p99 ms (baseline) | budget |
|---|---|---|---|---|---|---|---|---|
| `stand` at the spawn (`at=1125.34,3634.37,1915.81`, a forest) | 2.69 | 3.03 | 1.74 (1.69) | 357 (551) | 352 | 815 | - | ok |
| `fly` | 4.01 | 4.92 | 1.58 (1.51) | 267 (455) | 413 | 817 | - | ok |
| `sim` (50 bots at the spawn) | 3.36 | 5.31 | 1.97 (1.67) | 354 (588) | 371 | 815 | 1.88 (2.70) | ok |

The default `stand` (`at=0,1,0`) is open sea on this map, no longer the baseline's scene. Soak (50 bots, 1 min,
seed 1, a baked planet of 256 columns): 8.0 s, the same hash twice and in its replay.

## 2026-11-11: the air grid spike (ADR 0010, `prototypes/air`)

Reference machine, release build, `air mode=cost` (300 live steps of 1 s after 100 to warm up; `out/.lock`
held). A step runs once a second of world time, spread over the 20 ticks.

| planet | columns | state MB | step ms, 1 thread | per tick, 1 thread | step ms, 12 threads | per tick, 12 threads | target |
|---|---|---|---|---|---|---|---|
| Terra 4 km (N 6144) | 13,824 | 1.6 | 4.59 | 0.229 | 1.43 | 0.072 | 0.5 ms: ok |
| 8 km (N 12288) | 55,296 | 6.3 | 19.0 | 0.951 | 5.41 | 0.270 | over on 1 thread |
| 12 km (N 17376) | 110,976 | 12.7 | 37.7 | 1.887 | 9.53 | 0.476 | over on 1 thread |

The bake's climate (30 days of 10 s steps) on Terra: 5.4 s on all threads.

The bake's stages 5 to 8 (ADR 0042; `world-bake`, 8 threads of 12, seed 5): Terra 4 km 17.0 s to 22.5 s
(+5.4 s, of which the air model 4.2 s; peak 349 MB, +136 MB); 12 km 167 s to 233 s (+66 s, air 56 s; 2.7 GB).

## 2026-11-11: `run=fx`, the effects' benchmark (ADR 0031)

Reference machine, release build, 1920x1080 off-screen, `run=fx quick=1` three times on the 4 km planet (not
the full series; `bash tools/bench.sh` runs it in the small series from now on). `stand`'s view with bursts of
debris 2-14 m ahead kept at 4,096 live.

| run | reps | | fps_avg | frame_p50_ms | frame_p99_ms | frame_max_ms | cpu_ms_p99 | gpu_ms_p99 | ram_mb | vram_mb | fx_live_avg | cpu fx p50 | gpu fx p50 | budget |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| fx | 3 | median | 447.7 | 2.167 | 7.129 | 9.214 | 6.588 | 1.827 | 309 | 813 | 4085 | 0.065 | 0.060 | ok |
| | | worst | 444.2 | 2.187 | 7.464 | 10.161 | 7.175 | 1.835 | 309 | 813 | 4085 | 0.067 | 0.061 | ok |

- **The effects themselves:** 0.065 ms of the frame thread (the proposal was 0.05: missed, ADR 0031) and
  0.060 ms of the GPU (inside 0.15).
- **The p99 of 7 ms in two of the three reps** is not theirs: in every frame over 8.3 ms the frame thread
  waits 6-7.6 ms in `acquire` (the driver's `get_current_texture`) and the GPU's timed stages stay at 1.5-1.7
  ms, with `fx` at 0.05-0.1. The first rep has none (p99 2.77). Not looked into further.

## 2026-11-11: after the optimisation pass (ADR 0025)

Reference machine, release build, 1920x1080 off-screen, the default series (`bash tools/bench.sh`: the 4 km
planet, 3 reps at half length, and the filmstrips), 15 reps, none disturbed by a compiler. The pass's packages
A to J2 are in (ADR 0025), and the series gains `sim`: `stand`'s view at the spawn with 50 players walking,
digging and placing and water running (ADR 0025, S).

| series | planet m | run | reps | | fps_avg | frame_p50_ms | frame_p99_ms | frame_max_ms | cpu_ms_p99 | gpu_ms_p99 | ram_mb | vram_mb | chunks_meshed_per_s | missing_chunks_max | holes_max | draws_avg | quads_avg | budget | spikes |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| small | 4245 | stand | 3 | median | 566.4 | 1.61 | 2.464 | 3.398 | 2.296 | 1.697 | 322 | 811 | 0 | 0 | 0 | 402 | 401205 | | |
| | | | | worst | 563.1 | 1.629 | 2.487 | 5.476 | 2.31 | 1.699 | 325 | 811 | 0 | 0 | 0 | 402 | 401205 | ok | 0 |
| small | 4245 | fly | 3 | median | 459.3 | 2.059 | 4.236 | 11.159 | 4.043 | 3.071 | 427 | 813 | 952.4 | 0 | 0 | 447 | 214739 | | |
| | | | | worst | 452.1 | 2.102 | 4.327 | 11.611 | 4.15 | 3.116 | 427 | 813 | 952.3 | 0 | 0 | 447 | 215567 | ok | 76 |
| small | 4245 | orbit | 3 | median | 571.4 | 1.67 | 3.182 | 5.447 | 3.035 | 2.278 | 418 | 813 | 930.1 | 201 | 0 | 80 | 92280 | | |
| | | | | worst | 555.4 | 1.718 | 3.195 | 9.955 | 3.046 | 2.293 | 425 | 813 | 928.6 | 214 | 0 | 80 | 92415 | ok | 1 |
| small | 4245 | edit | 3 | median | 253.7 | 3.993 | 4.949 | 6.333 | 4.702 | 3.278 | 390 | 811 | 956.4 | 0 | 0 | 270 | 302022 | | |
| | | | | worst | 252.8 | 4.014 | 4.951 | 10.099 | 4.714 | 3.3 | 393 | 811 | 955.8 | 0 | 0 | 270 | 302043 | ok | 1 |
| small | 4245 | sim | 3 | median | 536.1 | 1.753 | 3.04 | 4.861 | 2.801 | 1.795 | 343 | 811 | 9 | 0 | 0 | 404 | 407885 | | |
| | | | | worst | 531.9 | 1.763 | 3.119 | 6.823 | 2.887 | 1.802 | 350 | 813 | 8.7 | 0 | 0 | 404 | 408016 | ok | 0 |

| series | planet m | run | reps | | players | tick_ms_p50 | tick_ms_p99 | tick_ms_max | tick_cores | job_wait_ms_p99 | worker_cores | frame_cores |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| small | 4245 | sim | 3 | median | 51 | 3.213 | 4.322 | 4.899 | 0.065 | 0.015 | 0.002 | 0.926 |
| | | | | worst | 51 | 3.251 | 4.553 | 5.124 | 0.065 | 0.043 | 0.002 | 0.926 |

- **Budget:** every run holds ADR 0004 in every rep. The worst p99 is 4.95 ms (`edit`), the worst frame 11.6 ms
  (`fly`). The tick holds the budget ADR 0004 now gives it: p99 4.6 ms at worst against 25.
- **Against the series before the pass** (below), medians:

  | run | fps | frame p99 ms | frame max ms | CPU p99 ms | GPU p99 ms | VRAM MB |
  |---|---|---|---|---|---|---|
  | stand | 257 → 566 | 4.93 → 2.46 | 9.3 → 3.4 | 4.64 → 2.30 | 3.28 → 1.70 | 1064 → 811 |
  | fly | 185 → 459 | 7.45 → 4.24 | 11.4 → 11.2 | 7.23 → 4.04 | 6.02 → 3.07 | 1064 → 813 |
  | orbit | 293 → 571 | 5.15 → 3.18 | 10.8 → 5.4 | 4.93 → 3.04 | 3.68 → 2.28 | 1066 → 813 |
  | edit | 178 → 254 | 6.94 → 4.95 | 13.3 → 6.3 | 6.63 → 4.70 | 4.55 → 3.28 | 1832 → 811 |

  `fly` and `orbit` no longer fail: their worst frames went from 17.8 and 23.1 ms to 11.6 and 10.0 ms.
  The spikes over 8.3 ms went from 118 to 78. `fly` has 76 of them; `orbit`, `edit` and `stand` 1, 1 and 0.
- **`stand` ends at 566 fps**, not the 800 of the pass's first target, which the developer dropped
  (2026-11-11).
- **`fly`'s 76 spikes** come in one burst in each rep, about 1.4 s of 9.5-11.6 ms frames 500-580 m into the
  flight; their place follows the flight's speed, not the clock.
  - The frame thread spends 7-8 ms of each such frame in `get_current_texture`, with 0.8 ms of CPU, while the
    GPU's timed stages stay at their usual 1.6 ms. So it is a wait in the driver, not our work.
  - It came with ADR 0025's J2: J1's build has none.
  - It depends on how video memory happens to be laid out, not on J2's code: J2 with the quad buffer at 12, 20
    or 24 MB (`quad_cap_m=`) instead of 16 has none, and standing still at that spot shows none either.
  - Which allocation triggers it is open; see ADR 0025's J2 row.
- **`orbit`'s missing chunks** went up, at most 214 against 162 before; not looked into.
- **`sim`:** 51 players cost the frame p99 0.6 ms against `stand` (3.04 against 2.46). The tick takes 3.2 ms of
  its 50 at p50 (0.07 of a core), and the meshing workers are nearly idle. The frame thread holds 0.93 of a
  core in every run: nothing caps the frame rate, and the driver's wait for the screen keeps it busy.

## 2026-11-10: before the optimisation pass (ADR 0025), with the traced light

Reference machine, release build, 1920x1080 off-screen, the default series (`bash tools/bench.sh`: the 4 km
planet, 3 reps at half length, and the filmstrips), 12 reps, none disturbed by a compiler. The first series with
the ray-traced lighting of ADR 0022; the baseline the optimisation pass (ADR 0025) is measured against.

| series | planet m | run | reps | | fps_avg | frame_p50_ms | frame_p99_ms | frame_max_ms | cpu_ms_p99 | gpu_ms_p99 | ram_mb | vram_mb | chunks_meshed_per_s | missing_chunks_max | holes_max | draws_avg | quads_avg | budget | spikes |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| small | 4245 | stand | 3 | median | 257 | 3.866 | 4.929 | 9.346 | 4.642 | 3.282 | 309 | 1064 | 0 | 0 | 0 | 402 | 588734 | | |
| | | | | worst | 255.4 | 3.9 | 5.357 | 15.962 | 4.94 | 3.302 | 340 | 1064 | 0 | 0 | 0 | 402 | 588734 | ok | 23 |
| small | 4245 | fly | 3 | median | 185.4 | 5.26 | 7.446 | 11.363 | 7.231 | 6.018 | 357 | 1064 | 951.8 | 0 | 0 | 450 | 535072 | | |
| | | | | worst | 183.5 | 5.295 | 7.603 | 17.75 | 7.353 | 6.13 | 371 | 1064 | 951.8 | 0 | 0 | 450 | 535804 | FAIL | 26 |
| small | 4245 | orbit | 3 | median | 293.4 | 3.455 | 5.148 | 10.799 | 4.931 | 3.684 | 357 | 1066 | 674.1 | 134 | 0 | 80 | 159722 | | |
| | | | | worst | 287.9 | 3.481 | 5.443 | 23.077 | 5.051 | 3.749 | 363 | 1066 | 662.5 | 162 | 0 | 80 | 159808 | FAIL | 25 |
| small | 4245 | edit | 3 | median | 177.7 | 5.603 | 6.94 | 13.276 | 6.634 | 4.552 | 333 | 1832 | 757.9 | 0 | 0 | 270 | 446613 | | |
| | | | | worst | 176.5 | 5.617 | 8.109 | 13.552 | 7.525 | 4.612 | 343 | 1832 | 755.7 | 0 | 0 | 270 | 446618 | ok | 44 |

- **Budget:** p99 holds everywhere (worst 8.1 ms in `edit`), but `fly` and `orbit` each have a rep with a frame
  over 16.7 ms (17.8 and 23.1 ms), so they fail ADR 0004. 118 spikes over 8.3 ms in 12 reps.
- **Against the series below:** the frame went from about 0.4 to 3.5-5.6 ms (frame rate a factor 10 down), VRAM
  from 495 to 1064 MB (1832 MB in `edit`), the mesh jobs from about 45 to 600-1000 µs.

## 2026-11-10: half-length series after the speed levers (ADR 0012)

Reference machine, release build, 1920x1080 off-screen, vsync off. **Half-length runs** from here on
(`length=0.5`: `stand` and `edit` 15 s, `fly` 30 s, `orbit` the same trip in 32 s, 5 s warm-up), 3 reps, 26
reps in 13 min, none disturbed by a compiler. `big` is the 1 km planet (N = 3072), `huge` the 4 km planet
(N = 12288, R = 4245 m). Not comparable one to one with the full-length rows below: `orbit` flies its trip
twice as fast, and `fly` covers half the lap.

| series | planet m | run | reps | | fps_avg | frame_p50_ms | frame_p99_ms | frame_max_ms | cpu_ms_p99 | gpu_ms_p99 | ram_mb | vram_mb | chunks_meshed_per_s | missing_chunks_max | holes_max | draws_avg | quads_avg | budget | spikes |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| big | 1061 | stand | 3 | median | 2913.4 | 0.342 | 0.608 | 1.022 | 0.281 | 0.256 | 158 | 495 | 0 | 0 | 0 | 447 | 540872 | | |
| | | | | worst | 2911.1 | 0.342 | 0.611 | 1.274 | 0.285 | 0.256 | 159 | 495 | 0 | 0 | 0 | 447 | 540872 | ok | 0 |
| big | 1061 | fly | 3 | median | 2839.2 | 0.321 | 0.588 | 1.014 | 0.4 | 0.29 | 162 | 495 | 944.2 | 0 | 0 | 451 | 560768 | | |
| | | | | worst | 2823.6 | 0.325 | 0.69 | 1.181 | 0.403 | 0.293 | 162 | 495 | 943.4 | 0 | 0 | 451 | 560861 | ok | 0 |
| big | 1061 | orbit | 3 | median | 4647.3 | 0.194 | 0.454 | 1.813 | 0.303 | 0.297 | 163 | 495 | 411.2 | 0 | 0 | 79 | 133169 | | |
| | | | | worst | 4635.8 | 0.195 | 0.459 | 2.557 | 0.304 | 0.297 | 163 | 495 | 411.2 | 0 | 0 | 79 | 133208 | ok | 0 |
| big | 1061 | edit | 3 | median | 2596.4 | 0.378 | 0.691 | 2.12 | 0.358 | 0.295 | 164 | 495 | 160 | 0 | 0 | 443 | 578883 | | |
| | | | | worst | 2593.9 | 0.378 | 0.694 | 2.444 | 0.389 | 0.296 | 164 | 495 | 160 | 0 | 0 | 443 | 578886 | ok | 0 |
| huge | 4245 | stand | 3 | median | 2519.2 | 0.396 | 0.665 | 1.367 | 0.339 | 0.306 | 159 | 495 | 0 | 0 | 0 | 492 | 677876 | | |
| | | | | worst | 2517 | 0.397 | 0.667 | 1.437 | 0.339 | 0.307 | 159 | 495 | 0 | 0 | 0 | 492 | 677876 | ok | 0 |
| huge | 4245 | fly | 3 | median | 2309.9 | 0.432 | 0.704 | 1.473 | 0.437 | 0.378 | 161 | 495 | 811.5 | 0 | 0 | 530 | 730160 | | |
| | | | | worst | 2302.2 | 0.434 | 0.706 | 1.918 | 0.451 | 0.379 | 162 | 495 | 809.3 | 0 | 0 | 530 | 730173 | ok | 0 |
| huge | 4245 | orbit | 3 | median | 3610.8 | 0.245 | 0.558 | 1.214 | 0.426 | 0.423 | 162 | 495 | 1889.6 | 32 | 0 | 193 | 299612 | | |
| | | | | worst | 3609.8 | 0.245 | 0.558 | 2.622 | 0.426 | 0.424 | 162 | 495 | 1888.8 | 32 | 0 | 193 | 299681 | ok | 0 |
| huge | 4245 | edit | 3 | median | 3084.2 | 0.309 | 0.589 | 2.447 | 0.294 | 0.21 | 164 | 495 | 181.1 | 0 | 0 | 251 | 399119 | | |
| | | | | worst | 3075.9 | 0.309 | 0.6 | 2.46 | 0.315 | 0.211 | 165 | 495 | 180.3 | 0 | 0 | 251 | 399122 | ok | 0 |

- **Budget:** all 24 reps hold ADR 0004 with no frame over 8.3 ms; worst p99 0.71 ms, worst frame 2.6 ms.
- **The 4 km planet** costs about 15% of the frame rate (`stand` 2,519 against 2,913 fps, 25% more quads) and
  holds the budget by a factor of 12. `orbit` there shows up to 32 missing chunks while it crosses 3.5 km
  between bodies at twice the full run's speed; `fly` has none.
- **Levers** (ablation in ADR 0012): the soak 2.8x faster; mimalloc 17% less meshing time; the frame numbers
  a few percent up, within the noise of a calm machine.

## 2026-11-10: engine base on the cube-sphere grid

Reference machine (RTX 3070, Vulkan), release build, 1920x1080 off-screen, vsync off, 10 s warm-up, 3 reps per
run, 24 reps, none disturbed by a compiler. `base` is the 531 m planet (N = 1536), `big` the 1 km planet of
the first playable (N = 3072, R = 1061 m); the moon is 177 m.

| series | planet m | run | reps | | fps_avg | frame_p50_ms | frame_p99_ms | frame_max_ms | cpu_ms_p99 | gpu_ms_p99 | ram_mb | vram_mb | chunks_meshed_per_s | missing_chunks_max | holes_max | draws_avg | quads_avg | budget | spikes |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| base | 531 | stand | 3 | median | 2326.6 | 0.324 | 0.925 | 2.199 | 0.803 | 0.28 | 158 | 495 | 0 | 0 | 0 | 366 | 398716 | | |
| | | | | worst | 2132.2 | 0.44 | 0.941 | 2.257 | 0.82 | 0.28 | 158 | 495 | 0 | 0 | 0 | 366 | 398716 | ok | 0 |
| base | 531 | fly | 3 | median | 2389 | 0.346 | 0.914 | 2.011 | 0.804 | 0.285 | 161 | 495 | 1163.4 | 0 | 0 | 380 | 402965 | | |
| | | | | worst | 2153.1 | 0.443 | 0.924 | 3.778 | 0.805 | 0.286 | 162 | 495 | 1148.6 | 0 | 0 | 381 | 403158 | ok | 0 |
| base | 531 | orbit | 3 | median | 3530.3 | 0.239 | 0.752 | 3.976 | 0.573 | 0.254 | 162 | 495 | 182.2 | 0 | 0 | 67 | 97747 | | |
| | | | | worst | 3142.7 | 0.272 | 0.787 | 19.764 | 0.581 | 0.261 | 162 | 495 | 182.2 | 0 | 0 | 69 | 100147 | FAIL | 1 |
| base | 531 | edit | 3 | median | 1219.4 | 0.814 | 1.499 | 3.061 | 1.347 | 0.348 | 160 | 495 | 2032.2 | 0 | 0 | 401 | 465117 | | |
| | | | | worst | 1203.8 | 0.832 | 1.503 | 3.229 | 1.358 | 0.348 | 160 | 495 | 2022.7 | 0 | 0 | 401 | 465132 | ok | 0 |
| big | 1061 | stand | 3 | median | 2090.8 | 0.44 | 0.973 | 2.535 | 0.795 | 0.323 | 157 | 495 | 0 | 0 | 0 | 445 | 471932 | | |
| | | | | worst | 2087.5 | 0.44 | 0.976 | 2.556 | 0.871 | 0.328 | 158 | 495 | 0 | 0 | 0 | 445 | 471932 | ok | 0 |
| big | 1061 | fly | 3 | median | 2167.1 | 0.435 | 0.993 | 1.88 | 0.871 | 0.341 | 163 | 495 | 942.5 | 0 | 0 | 450 | 486474 | | |
| | | | | worst | 1853 | 0.499 | 0.999 | 9.036 | 0.878 | 0.342 | 163 | 495 | 918.7 | 0 | 0 | 450 | 486650 | ok | 1 |
| big | 1061 | orbit | 3 | median | 3145.4 | 0.27 | 0.786 | 1.885 | 0.591 | 0.262 | 162 | 495 | 182.9 | 0 | 0 | 81 | 119134 | | |
| | | | | worst | 3111 | 0.274 | 0.823 | 3.32 | 0.603 | 0.265 | 163 | 495 | 182.9 | 0 | 0 | 82 | 120136 | ok | 0 |
| big | 1061 | edit | 3 | median | 1175.6 | 0.857 | 1.506 | 2.444 | 1.365 | 0.353 | 159 | 495 | 2249.1 | 0 | 0 | 441 | 512814 | | |
| | | | | worst | 1175.3 | 0.858 | 1.524 | 2.486 | 1.383 | 0.355 | 159 | 495 | 2248.8 | 0 | 0 | 441 | 512820 | ok | 0 |

- **Budget:** 23 of 24 reps hold ADR 0004 with a wide margin (worst p99 1.5 ms). One `orbit` rep on the small
  planet had a single 19.8 ms frame; the engine's own work in that frame was 0.5 ms, so the time was outside
  it (presenting or the OS). Three more `orbit` reps with the present call timed did not repeat it (worst
  frame 2.1 ms). One `fly` rep on the big planet had a 9.0 ms frame of the same kind (0.3 ms of engine work).
- **Streaming:** no missing chunks and no holes in any run, on either planet, across the seams the `fly` lap
  crosses.
- **Against the spike** (flat grid, 500 m, greedy quads): about 5x the quads per frame (400,000 against
  84,000: one quad per block face, and no per-direction ranges) at the same or higher frame rate
  (`stand` 2,327 against 2,033 fps); `edit` is slower (1,219 against 1,587 fps) and still 5x inside budget.
- **Looked at:** filmstrips of `fly` and `orbit`, and full-size stills at a seam and at a cube corner
  (`run=stand at=0,1,1` and `at=1,1,1`): the sphere is round, the grid turns at the seams, no cracks.
- **LOD seams (2026-11-10):** skirts close them: every chunk draws its own border walls two cells under
  the surface, so a coarser neighbour's different surface shows as a step, never a hole (`docs/images/
  lod-skirts.png`). Quick runs after: `fly` 2,253 fps / p99 0.95 ms, `edit` 1,963 fps / p99 1.16 ms,
  `orbit` 3,497 fps; about 15% more quads at the worst view. The full series above predates skirts.
- **With player movement (2026-11-09, ADR 0007, full series, after skirts):** every run holds p99 (worst 1.2 ms,
  `edit` on the big planet) and streaming (no missing chunks, no holes); `stand` 2,786 / 2,485 fps, `edit`
  2,257 / 2,196 fps (base / big). Three of six `orbit` reps had one frame over 16.7 ms (16.5, 29.5 and
  31.3 ms) with under 1 ms of engine work and 0.15 ms presenting: the same outside-the-frame stall as above,
  now more often. `orbit` flies with `Move`, so the movement code does not step in it.
- **Chasing that stall (2026-11-10):** it did not come back in 8 full `orbit` reps on the same build (worst
  frame 2.3 ms, 4,600 fps against the series' 3,900, so the PC was busier that night), nor with the bench's
  `tasklist` sampler running alongside. Ruled out: the RAM/VRAM probe on the frame thread (worst 0.74 ms);
  plain CPU load (16 busy processes: worst frame 9.7 ms, never 30). The stalls are one and two Windows time
  slices long (about 15.6 ms each), outside the engine's work. Spikes now also report `prev_tail_ms` (the
  previous frame's work after present) and `between_ms` (time in winit's loop between frames), so every
  millisecond of a spike is accounted for; under forced load the lost time lands in `between_ms`. The next
  spike in a series names its place.
- **Not built yet:** textures from images, lighting beyond one sun, shadows, transparency.
