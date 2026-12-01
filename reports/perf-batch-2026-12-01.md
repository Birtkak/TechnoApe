# Perf batch, night of 2026-12-01

The overnight optimisation batch (ADR 0096) went down `docs/perf-debt.md`, biggest CPU win first. Every
change is exact: the old path stays in the tests as the reference and gives the same numbers, and each test
was seen red with a deliberate slip. Every engine change had a fresh review before it was merged. All the
numbers are from the play build, measured alone with `slot.sh measure`, and are CPU on the thread named. No
change touched the GPU.

## What was won

| Item | Thread | Before | After | Merged |
|---|---|---|---|---|
| A fire warms the air: the near gas's step at its 20,000-cell cap (ADR 0303) | server tick | about 22 ms a step (amb 8-11, transport 7-10.5) | about 10 ms (amb 0.5-1, transport 6-9) | 90e57e16 |
| Body temperature: the felt rays, a whole set of 384 (ADR 0296) | server tick, and a client frame's share | 23.8 ms | 13.3 ms | 0ac3477b |
| The air's landing (every 10 s): the water cycle's `Liquids::own` | server tick | 150 ms (worst tick 185) | 33 ms (worst tick 96) | 2cbc7569 |
| `s_cool` (once a second): `wake_water`'s rest heats | server tick | median 30.6 ms | 22.5 ms | 2cbc7569 |
| The water step's walks (`forget_matching`, `settle`'s gather, every 15 steps) | server tick | `water` median 32 ms, 3.91 s in 60 s | 21.7 ms, 2.14 s | 54807a51 |

The last four rows were measured on the Luna bug save (2026-11-28_22-41-54, 50,310 stored columns), played for
60 s at the server's pace. Over that minute, ticks over 20 ms fell from 197 to 154 and the worst tick from
185 ms to 75 ms.

## Tried and dropped

- **The snow second's memo** (one weather `here` per column a second): 15.7 ms before, 15.5 and 16.0 after,
  with the same hash. No gain. Noted in the row.
- **The wind sea** (117,197 cells on the Luna save): 1.4 ms of air and 5.8 ms of step, once a second. That is
  under 1 % of the tick and never a spike, so it was left. Noted in the row.
- **Skipped as too small:** the guide diorama (costs only while a guide is open) and the herds' walk (tens of
  microseconds, and an awake list would change the animals' order).

## What is left on the list

- **The water seconds on a big stored world** (row "The server's once-a-second water phases"):
  - `settle` lays the same 44,000-node body flat again every other call: gather 10-12 ms, `lay` 7-9 ms. Its
    woken shore brings it back. Skipping a body that was laid and has not moved since would fix it, but that
    changes behaviour and has to be checked.
  - `relay` costs 7 ms once a second.
  - `wake_water`'s `g.air` costs 4-7 ms.
  - `seep` costs 4 ms, with bursts of 35-48 ms.
  - The landing still costs 33 ms.
- **The orbit run's spike at 3 s:** frame_max about 41-45 ms. Not looked into.
- Every other open row in `docs/perf-debt.md` is as it was.

- **The slot cubes with a window open** (row 0233): `pose` costs 2.57 ms against 0.34 ms with it shut. The
  looks are already kept, so what remains is moving 146,000 rects (0.9-1.0 ms, memory-bound) and uploading them
  (about 5 MB a frame). A reserved buffer with the two lists uploaded apart was tried; the gain was within noise,
  so it was dropped. The win needs the renderer: each look drawn once into an atlas, so a slot is one textured
  quad.
- **The cave walk on every load** (row 0237): 20 s of CPU, 2.8 s on six cores. The walks ask `ground_r` at
  fractional points, so no column cache gives the same caves. The fix is a cheaper `height_at` or a coarser walk,
  and the coarser walk would change the caves.
- **The meteorite's strike:** 201 ms in one tick, but only from the dev `/meteor` command.

## The fast gate on main (54807a51)

`bash tools/slot.sh measure bash tools/check.sh fast` returned `ok: false` on two things, both already on main before
this batch:

- **The `lake` view** differs from its baseline: 7.7 % in the gate, 5.408 % under `views.sh` alone.
  - Main from before the batch (88d70f48) gives the same 5.408 % under `views.sh`.
  - Both builds match the baseline to 0.000 % when the shot runs by itself.
  - So the shot depends on load (the views run side by side), not on tonight's changes. The baseline was not
    accepted.
- **`run=sim` is over budget.** Two runs of each build, `slot.sh measure`:
  - Before (88d70f48): p99 9.9 and 10.3 ms.
  - After (54807a51): p99 10.0 and 9.5 ms, p50 7.7 -> 7.3-7.5 ms.
  - It was over budget before the batch, and this batch did not cause it.

Everything else in the gate passed:

- The tests.
- The soak, with 50 bots, and its replay (the same hash).
- `stand`: p99 6.0 ms. `fly`: p99 6.3 ms.
- The other views.
- The feel report.

The speed guard flagged nothing, so `tests/perf/baseline.json` needed no `accept-perf`.

The soak's slow-tick list (report only): 1,019 of 1,200 ticks were over 20 ms. The clock runs 32 times faster
there, with 30,000 stored columns. The worst tick was 186 ms (`water` 92, `s_snow` 40, `gas` 14). `s_snow` and
`settle`'s re-laying are the next server items.
