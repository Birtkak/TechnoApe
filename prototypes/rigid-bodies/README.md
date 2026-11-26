# Rigid bodies of blocks: our own solver (ADR 0226)

**Question.** Can a small solver of our own move bodies made of blocks (ejecta, cut-off ground, vehicles, ships up to
about 100k blocks) stably, deterministically and cheaply enough to build the engine's bodies on? These are the tests
ADR 0226 sets: a stack of 10 blocks, a 1000-block ship at rest, 500 ejecta, a crash, the same hash on every run, and
the ms per tick. Three more were added along the way: crates on a deck, a lone tumbling cube that must never gain
energy, and 27 cubes spawned inside each other.

**Answer, short: yes.** All ten checks pass at 4 substeps of 4 iterations a 60 Hz tick. The numbers below are from
one thread, release, `target-cpu=native`:

| test | result | ms/tick mean / max |
|---|---|---|
| stack10 (offset 2 cm a layer, 10 s) | top drifts 6.5 mm, 3 cm settled in all, all asleep | 0.07 / 1.0 |
| ship1000 (10^3 dropped 1 m) | at rest within 2 mm, no tilt, no jitter after 3 s, asleep at 0.83 s | 0.10 / 1.2 |
| crates_on_deck (3 crates on an 8x8x2 deck) | within 8.5 mm, all asleep | 0.11 / 1.5 |
| crash216 (6^3 at 27 m/s, turned and spinning) | no tunnelling (deepest 4.3 cm), comes to rest face down | 0.06 / 0.5 |
| ejecta500 (thrown at up to 20 m/s, spinning) | none through the ground, all 500 asleep by 15 s, deepest 5 cm | 3.5 / 26 |
| same_hash | identical hash on two runs | |
| big100k (50 x 50 x 40 on the ground) | at rest within 2 mm, asleep | 3.0 / 15.7 (awake) |
| tumble (50 seeds, lone cube) | worst gain 0.004 J/kg in a tick: the solver is passive | |
| overlap27 (packed spawn) | parts at 6 m/s at most, 3 mm of overlap left, none through the ground | 0.5 / 10 |

## How it works (what the engine takes over)

- **A body** is its own block grid with an f64 pose (centre of mass, quaternion), velocity and spin. Mass, centre
  and inertia are summed from its cells (a cube's own m/6 plus the parallel axis).
- **Contacts** are points probed against a grid. A body's points are its surface lattice corners, plus the
  quarters of its convex edges (an edge with one solid cell of the four around it). Without the edge points, two
  faces offset diagonally touch at only two corners, a line, and the stack falls over (seen). Each pair is probed
  both ways (A's points against B's grid, B's against A's) and the world's surface points against each body. A point
  inside a solid cell escapes through its nearest open face. A point within 10 cm of a solid face is a
  *speculative* contact, which only stops the gap from closing faster than it can.
- **Solver:** sequential impulses with Coulomb friction (0.6) and two tangents. Warm starting is keyed by the point,
  and an impulse is reused only when its normal is unchanged (dot > 0.99). Reusing it after a normal flipped, from
  the face below to a side face, threw the stack sideways (seen). The order is Box2D v3's (Catto's soft step):
  gravity, solve with soft contacts (30 Hz, damping ratio 10, a push of at most 2 m/s), integrate, then 3 relax
  iterations without the push.
- **Substeps:** 4 a tick, up to 8 by speed (no body moves more than a quarter block a substep). One substep with 10
  iterations tipped the stack, and 20 iterations still drifted 15 cm. 4 x 4 holds it to 6 mm for less work.
- **Deep overlap** (a pair more than 8 cm into each other): all of that pair's contacts push apart along the line
  between the two centres until the pair is clear (1 cm). Face normals from deep inside disagree within one pair,
  for example +y and -y, and lock the two bodies for ever or fling them (53 m/s was seen). A point deep in the
  ground with no open face nearby escapes upward to the first open cell. Without that, bodies fell through to
  bedrock (seen).
- **Sleep:** a body below 5 cm/s, linear and at its rim, for 0.5 s. A sleeping body is a fixed collider and wakes
  only when struck (approach speed over 10 cm/s), never from resting depth: waking on depth kept piles awake for
  ever (seen).
- **Determinism:** f64 throughout, no hash maps (`BTreeMap`/`BTreeSet`), fixed order, no transcendental functions
  in the step: one hash on every run. Cross-machine agreement is not yet tested (the server is the authority
  anyway).

## Open, for the engine

- **Edge-against-edge** contacts between two turned bodies are only sampled by the quarter points; two blades
  crossing could still pass a little into each other. The deep rule catches it, but a true edge test may be needed
  for ships.
- **The world here is flat with uniform gravity.** The engine probes its cube-sphere cells, escapes along the planet's
  up, and pulls by `phys::pull`. The world-point pass is a shortcut: it scans only the ground's plane, where the
  engine would scan the surfaces of the chunks a body overlaps.
- **Cost** (principle 14, for `docs/perf-debt.md` when it lands): ejecta500 at 3.5 ms mean and 26 ms max, and
  big100k at 16 ms max while awake, are over budget on one thread. Ideas, cheapest first:
  - Probe only the points near the other grid: a coarse occupancy tree per body, so a ship's 14.7k points become its
    few hundred near the ground.
  - Build contacts in parallel (rayon, by pair).
  - Solve islands in parallel.
  - Skip the world's points under a face-down body: its own points already cover the plane.

Run: `cargo run --release [test]` (with `CARGO_TARGET_DIR` outside the repo). Knobs `SUBS=`, `ITERS=`, `RELAX=`,
`NOWP=1` (no world points); `TRACE=1 FROM=tick` prints the fastest body; `ENERGY=1` prints the ticks where total
energy rose.
