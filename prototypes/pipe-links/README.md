# pipe-links: what does a pipe network cost on the water's own scheme?

**Question.** `docs/design/networks.md` wants pipes on the scheme `liquid.rs` uses between gaps (ADR 0020), in the
same integer units, so a pipe's open end and the world's water are one ledger. What does a network of 10,000 pipe
blocks cost a step that way, does the water arrive, and is every pipe block a node or one node a straight run?

**How.** `main.rs`, no dependencies: `rustc --edition 2021 -O -C target-cpu=native main.rs`, then run it. The water's
constants and its step (a half-link holds a speed that is never negative, every flow is taken from the old state and
then moved, one scaling a node so none goes under zero), with a pipe's head rising steeply once it is over full. A sea,
a pump of 10 blocks of head, pipes of a quarter block bore, a tank at each end. Two ways:

- **cells**: every pipe block is a node.
- **runs**: a straight run between two junctions is one node; its links weigh the run's length.

Left out: the water's carried momentum, layers, heat and steam.

**Answer** (the dev PC, one thread, 2026-12-09, the PC shared; 60 steps a second as the water has):

| Network | Nodes | A step | A second of play | Flow, steady | Steady after |
|---|---|---|---|---|---|
| line of 100, cells | 100 | 0.9 us | 0.05 ms | 2,064 units/s | 83 s |
| line of 100, runs | 1 | 0.02 us | 0.001 ms | 2,089 units/s | 66 s |
| line of 1,000, cells | 1,000 | 13 us | 0.8 ms | 192 units/s | 355 s |
| line of 1,000, runs | 1 | 0.02 us | 0.001 ms | 209 units/s | 804 s |
| line of 10,000, cells | 10,000 | 148 us | 8.9 ms | 2 units/s at 30 min | not in 30 min |
| line of 10,000, runs | 1 | 0.04 us | 0.002 ms | none | never |
| trunk of 100 with 100 branches of 99, cells | 10,000 | 166 us | 9.9 ms | 7,698 units/s | 74 s |
| the same, runs | 200 | 3.4 us | 0.2 ms | 7,688 units/s | 68 s |

(4,096 units are one block of water. By hand a 100 block line should carry 2,118 units a second and a 1,000 block line
212: both ways are within a tenth of it.)

- **Cost is no worry.** A pipe node costs 9 to 17 ns a step, where a moving water column costs 115 ns
  (`prototypes/liquids`). 10,000 pipe blocks in steady use, which never sleep, are 9 to 10 ms of one thread a second
  of play: about 1 % of it. As runs they are fifty times cheaper again.
- **It conserves exactly.** No network lost or made a unit.
- **Cells and runs carry the same flow**, within a tenth, and split it the same way: of the 100 tanks the first gets
  a tenth of all the water and the last none. A trunk no wider than its branches starves its far end, as a real one
  does.
- **A pipe is a balloon at the water's own stiffness.** `liquid::K` (16) lets a pipe swell by a third under 5 blocks
  of head, and the pump must first pump that swelling in: a line of 100 is steady after 70 to 80 s, one of 1,000 after
  6 to 13 minutes. Eight times stiffer (`main 128`) a run of 1,000 is steady in 74 s, but cells then ring: the line of
  1,000 as cells was not steady in 30 minutes. A stiffer water suits runs, not cells.
- **The integers eat about 0.7 block of head a kilometre.** A link's pull under about 3 units of head a block rounds
  to nothing against the friction's one unit a step, so the line of 10,000 hardly moves with 10 blocks of head. Pipes
  of a planet 4 km wide are far shorter; a build that wants long lines keeps more bits under a unit of speed.

**So:** build pipes as **cells** first. It is the water's code as it stands, a pipe block's heat, steam and bursting
have a place of their own, an edit changes one node, and 10,000 blocks cost 1 % of a thread. Runs are the batch's
answer if pipes ever show in a profile, and bring the stiffer water with them.

Throwaway: nothing here is used by the game.
