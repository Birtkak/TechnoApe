---
name: gate-and-perf
description: Run the gate (tools/check.sh fast or full), accept a perf baseline, share the PC with slot.sh, run a soak, replay or ground report, or run the full benchmark. Use before saying work is done, merging, or quoting any speed number.
---

# The gate, performance and sharing the PC

## The gate: what "done" means (ADR 0011, 0018)
| Tier | Command | Time | Runs | When |
|---|---|---|---|---|
| Fast | `bash tools/slot.sh measure bash tools/check.sh fast` | ~95 s after a build | 1 min soak, `stand`, `fly`, `sim` | After every change |
| Full | `bash tools/slot.sh measure bash tools/check.sh` | ~4.5 min (5.5 after a release build) | tests, soak + replay, quick benchmark, fixed viewpoints, a played run's feel report | Handovers |

Each prints one JSON verdict; its `seconds` field shows where the time went.

## Perf baseline (ADR 0025 K)
Both tiers hold every benchmark run to `tests/perf/baseline.json` via `tools/perf.py`: frame-thread work, GPU
stages, job time, VRAM, sim tick. Slower on purpose → `bash tools/check.sh accept-perf`, and the commit says why
(and names its `docs/perf-debt.md` row). The baseline is accepted on main after merging.

## Builds for numbers
Any performance number comes from a release build: fat LTO, one codegen unit, `target-cpu=native`. Exception:
the gate's speed guard runs the `play` build against its own baseline, so the gate needs no fat-LTO link.
One sccache serves every worktree (configured in the cargo home's `config.toml`, 6 jobs per cargo).

## Sharing the PC (ADR 0096)
| Wrapper | For | Concurrency |
|---|---|---|
| `bash tools/slot.sh job <cmd>` | builds, test runs, shots, films | two at a time |
| `bash tools/slot.sh measure <cmd>` | speed runs, soaks, the gate: anything whose numbers are kept | alone; holds `out/.lock` |
| `bash tools/slot.sh quiet bash tools/bench.sh` | the full benchmark (takes the lock itself) | alone |

## Soak, replay, ground report
- Soak: `technoape-server soak=1 bots=50 minutes=10 seed=1`. A failure prints its repro line and writes
  `out/soak-fail.rec`.
- Factory: `technoape-server factory=1 size=1 warm=5 minutes=5` stands `/start factory` on flat ground, always the same one, and prints one JSON
  line: the tick and its parts, memory, bytes sent to a player, robots in the air, launches, and each step's [made, planned] a minute. `size=3` has
  some 1,000 robots in the air (the late game's goal). A step far under its plan is a jam: `look=1` or `look=<step>` says why. Frames on the PC:
  `run=play save=0 gen=33 acts="1:say:/start factory" seconds=60`.
- Record: a dedicated server records to `out/rec/` only with `record=1` (or `record=file`).
- Replay: `technoape-server replay=file until=tick` replays headless and dumps the players.
- Ground report (ADR 0063): `technoape-server report=1 seed= planet=` prints provinces, caves, heat, every
  mineral's bodies, blocks, ingots against `docs/design/ore-budget.md`, nearest distance and depth, and
  `made_hash`; Luna's under `luna` (provinces, baked tubes, caves, minerals).

## Full benchmark
`bash tools/bench.sh` (~8 min for the 4 km planet and filmstrips; add `base` or `huge` for the other planets,
~6 min each; repeats reps a compiler disturbed), then `python -I tools/summarize.py`. Results go in
`docs/benchmarks.md`. **Do not compile while it runs.**
