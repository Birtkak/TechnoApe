# wire-tree: what does one wire network cost to solve?

**Question.** `docs/design/networks.md` leaves the wire solver "to be decided by a spike": flows summed along a tree in
one pass, or a voltage a node relaxed over sweeps. What does each cost on one network of 10,000 nodes, beside the
power pool `engine::power` has today?

**How.** `main.rs`, no dependencies: `rustc -O -C target-cpu=native main.rs`, then run it. It builds a random tree
(5 % sources of 3 kW, 60 % loads of 60 to 300 W, cables of 1 to 30 m of 10 mm2 copper, 240 V) three times, bushy to
stringy, and times each solver on one thread.

**Answer** (the dev PC, one run, 2026-12-09, the PC shared):

| Tree (deepest node) | Pool | Tree, two passes | Relaxed, cold | Relaxed, after one load doubles |
|---|---|---|---|---|
| bushy (28) | 13 us | 37 us | 171 ms, 3,734 sweeps | 0.09 ms, 2 sweeps |
| middling (389) | 13 us | 40 us | 236 ms, 5,716 sweeps | 0.16 ms, 4 sweeps |
| stringy (4,001) | 13 us | 48 us | 296 ms, 5,740 sweeps | 0.73 ms, 14 sweeps |

- The tree solve costs three to four times the pool and is still nothing: 10,000 nodes in under 50 us, and a network
  is solved again only when a source or a load changes, or once a second for its stores.
- The relaxed solve is 4,000 to 6,000 times dearer from cold (a load, a split, a joined network). Its warm numbers
  look cheap but are not to be trusted: it stops when no node moves 1 mV in a sweep, and a relaxation this slow meets
  that rule long before it is right.
- A limit of the tree model seen in the stringy run: with every cable at one fixed voltage, a line pushed far past
  what it could carry books a loss larger than the supply. In play a cable melts long before that, so the loss stays a
  small share; the build must cap a cable's flow at its rating, not trust the sum.

Throwaway: nothing here is used by the game.
