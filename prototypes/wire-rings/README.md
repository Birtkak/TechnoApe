# wire-rings: what do rings in a wire network cost to solve?

**Question.** A tree of cables is solved in one pass (`prototypes/wire-tree`). A player also closes loops. The plan:
the tree's pass plus one unknown a ring (the current round it), a small dense K x K solve. Is that exact, what does it
cost to set up after an edit and to solve, how does the cost grow with the rings K, and how does it compare with
relaxation? Where does the dense solve stop being affordable?

**How.** `main.rs`, no dependencies: `rustc -O -C target-cpu=native --edition 2021 main.rs`, then run it (one JSON line;
`BREAK=1` flips a sign so the checks can be seen failing). N = 10,000 nodes, the same trees as wire-tree plus K extra
cables (random ends, 1 to 30 m, never a copy of a tree cable). Solver A: setup once a topology = a unit current round
each ring through the tree gives matrix A (K tree passes), then Cholesky; a solve = tree pass, pass down for
potentials, chord potentials, two triangular solves (K^2), second tree pass with the chord currents injected. Solver B:
Gauss-Seidel on node potentials, until no node moves 1 mV (at most 20,000 sweeps), cold and warm after one load
doubles; its error is the largest difference in any cable's power from solver A. Checks asserted before any timing:
(1) N = 300, K = 20 against the dense node equations, every cable within 1e-9; (2) on every network the current-law
residual at a node and the voltage-law residual round a ring under 1e-6 (they were 1e-11 or less); (3) K = 0 gives the
tree's flows. Check 1 was seen failing with a sign flipped. The slab is a g x g grid of 1 m cables (K = (g-1)^2), one
3 kW source at a corner, 100 W on every tenth node; its spanning tree is a comb (each row hangs from its left
neighbour, column 0 hangs down).

**Answer** (the dev PC, one run, 2026-12-10, the PC shared). Solve = mean of 14 to 2000 repeats.

Trees of 10,000 nodes, setup / solve (relaxation: cold sweeps, ms, error W; error against solver A):

| K | bushy (reach 4) | middling (reach 50) | stringy (reach 2000) |
|---|---|---|---|
| 0 | 0.08 ms / 63 us; relaxed 20,000 sweeps (cap), 1109 ms, 37,755 W | 0.09 ms / 35 us; 20,000 (cap), 916 ms, 29,518 W | 0.05 ms / 37 us; 4,827 sweeps, 222 ms, 23,620 W |
| 1 | 0.10 ms / 52 us | 0.07 ms / 22 us | 0.09 ms / 34 us |
| 10 | 0.37 ms / 63 us; 20,000 (cap), 1130 ms, 11,580 W | 0.21 ms / 26 us; 13,978, 514 ms, 9,841 W | 0.35 ms / 43 us; 4,039, 193 ms, 7,153 W |
| 100 | 3.8 ms / 61 us | 1.8 ms / 40 us | 3.0 ms / 40 us |
| 1000 | 252 ms / 518 us; 418, 24 ms, 1,167 W | 190 ms / 492 us; 491, 22 ms, 364 W | 208 ms / 572 us; 454, 22 ms, 1,268 W |

Warm relaxation after one load doubles: 2 to 10 sweeps below 0.4 ms at K = 1000 and the stringy ones, but still 20,000
sweeps (1 s) at K = 0 and 10 on the bushy tree; the error stays what the cold one left (about 0.35 to 38 kW).

Slabs, setup / solve (relaxation: cold sweeps, error W):

| g | K | setup | solve | relaxed | largest cable (W) |
|---|---|---|---|---|---|
| 5 | 16 | 0.01 ms | 0.4 us | 1 sweep, 114 W | 114 |
| 10 | 81 | 0.19 ms | 3.8 us | 1 sweep, 462 W | 495 |
| 20 | 361 | 9.6 ms | 61 us | 1 sweep, 1,509 W | 1,535 |
| 30 | 841 | 108 ms | 317 us | 1 sweep, 1,504 W | 1,515 |
| 100 | 9,801 | not run (dense: 770 MB, about 3e11 flops) | | 1 sweep, no reference | |

- Solver A is exact: the dense solve agrees to 1e-9, both Kirchhoff laws hold to 1e-11 on every timed network, K = 0 is
  the tree's flows. A solve is cheap at any K tried: 20 to 60 us up to K = 100, about 0.5 ms at K = 1000 (the 2 ms a tick
  holds with room), a slab of 841 rings 0.3 ms.
- Setup is the cost: it grows with K^3 (fill K tree passes, Cholesky K^3/3). K = 10 is 0.2 to 0.4 ms (a split of a
  10,000 node network under 2 ms holds), K = 100 is 2 to 4 ms (over 2 ms), K = 1000 is 0.2 to 0.25 s, the 30 x 30
  slab 0.1 s. Placing one segment under 50 us holds for no K above 0 here (K = 1 is already 70 to 100 us, mostly the
  scratch buffers); so setup must not run per placed segment, only when a ring is closed or opened, or be redone
  incrementally. The dense solve stops being affordable somewhere past K = 100 for a per-edit budget of 2 ms, and
  around K = 1000 (a 1 GB class matrix for K about 10,000) for anything per tick.
- Relaxation is not just slower but wrong when it stops: cold it hits the 20,000 sweep cap on the bushy and middling
  trees at K = 0 and 10 with errors of 10 to 38 kW (the most a cable carries is 20 to 45 kW); even at K = 1000 it stops
  with errors of 0.4 to 1.3 kW. In the slabs it stops after one sweep (1 mV is bigger than every potential in a 1 m
  cable grid), so its answer is close to nothing and its error equals the largest cable. Its 1 mV rule fits neither
  small potentials nor long thin trees.
- Limits met: the dense matrix is K^2 memory (8 MB at K = 1000); chords between random far nodes (as here) are worse
  than a player's local rings, which would make a sparser and smaller A, and a smarter tree for the slab than the comb
  was not tried; the loss on the bushy tree K = 0 (585 kW against 3 kW sources) shows again that a cable's rating, not
  the sum, has to cap its flow.

Cut for time: the timed solve repeats are 14 at K = 1000 rather than hundreds; relaxation was run once, not repeated;
the 100 x 100 slab has no solver A reference.

Throwaway: nothing here is used by the game.
