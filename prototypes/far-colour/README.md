# Far colour spike: what speckles a far forest, and does averaging cure it

First spike of `reports/Distant rendering and LOD options.md` (2026-11-30), on bug 2026-11-29_15-19-14
("lods are still ugly") and what ADR 0305 left open: the colour speckle of far forest.

**Question.** A far cell (8 m and up, `heights::FLAT_CANOPY`) is leaves or ground by four sample points, in the
colour of the highest crown found. Does colouring it by what its whole area holds remove the speckle, and what
does that cost a far tile?

**Answer: yes for the leaves, no for the white dots, and neither cause was the one expected.** The code is in the
engine behind `farcolour=1` (off by default), not in this folder.

## What speckles a far forest, by experiment

Same view each time (`at=-0.708737,0.618796,-0.338797 eye=3000`, seed 1337, planet 6144), one rule changed
at a time, frames compared by eye and by number.

Step 1 (2026-11-30), a cell is its leaves and carries its cover:

1. **Canopy cover alone: no visible change.** A cell that carries how many of 16 points lie under a crown, mixed
   leaf-to-meadow in the shader, changed almost nothing.
2. **The season's stagger is the largest cause.** The shader gives every level-0 column its own offset into the
   season (`stagger`, so trees turn one by one). A far cell reads the offset of its corner column, so while a
   season turns, each 8-64 m cell shows a different moment of it: the olive, yellow and brown salt and pepper of
   the bug's screenshot. A far cell holds many trees: its leaves are now the mean over the stagger's spread
   (four points of it, the eighths).
3. **The species picked a cell is the second cause.** "The highest crown of four points" flips between
   species cell by cell. The commonest leaves among the cell's 16 points flips less. The commonest in the whole
   tile is calmer still but wipes out the difference between kinds of forest: not taken.

Step 2 (2026-12-01), two colours a cell, to cure the white dots of a snowy forest:

4. **A far cell under trees now stays its ground and carries its canopy beside it.** The cover rides in the four
   bits over the block's id, as before (a quad's bits 20-23); the leaves go as their place among the cutout
   blocks, 8 bits, in the tile (`HeightTile::leaf`), and onto the quads after meshing (`mesh::leaves_onto`, bits
   24-31, free above level 0; a quad over columns of different leaves is cut into one a column). The shader
   finds the leaves' block in a look row's free word and mixes the ground's own colour and the leaves' by the
   cover (`canopy_mix`). The mesher is not touched.
5. **It works, and the white dots stay.** A forest keeps its kinds as a soft tint, the light-green speckle is
   gone, and a thin forest shows its real ground in proportion. But the dots are not thin canopy: a diagnostic
   frame shows them to be **single cells whose ground block is snow**, scattered through the forest. The far
   ground is picked at one jittered point a cell: what blends two biomes at 1 m is a salt and pepper at 8-64 m.
   The weather's lying snow then whitens a lighter cell more than a dark one. Step 1 hid them better (all
   leaves from a quarter of a canopy), by being wrong about the ground.
6. **A cell's cover averaged with its eight neighbours': tried, little change, taken out.** The cover is not
   what jumps from cell to cell.
7. **A trap for whoever goes on:** `ground_tint` repaints every green top of a far grass block as meadow. A
   colour mixed before it is thrown away, which cost this step three diagnostic builds; the mix comes after it.

Two things the new rule changes besides: a plant whose top is not leaves (a cactus) no longer paints a far cell
(one cactus at a sample point made an 8-64 m cactus), and a far forest cell is lit as ground, not as a plant
(no normal bent toward up, no crown shade).

## Numbers

`run=stand ... quick=1 capture_ms=400 capture_w=1600`, the `play` build, the PC shared with other sessions
(so the job times are rough: two to four runs each, one outlier of 5158 us left out).

| view | rule | far tile job, us (avg of all jobs) | quads | GPU p50, ms |
|---|---|---|---|---|
| 3 km up | four points (today) | 561 - 584 | 1,061,935 | 6.5 - 7.1 |
| 3 km up | step 1 | 732, 761 | 1,061,751 | 7.0 - 7.1 |
| 3 km up | step 2, two colours | 732, 759 | 1,073,032 | 6.8 - 7.3 |
| 10.6 km up (the bug's view) | four points | 247 - 319 | 836,716 | 3.45 - 3.46 |
| 10.6 km up | step 1 | 524, 612 | 836,517 | 3.58 - 3.60 |
| 10.6 km up | step 2, two colours | 484, 493 | 839,495 | 3.46 - 3.47 |

- **CPU: worker threads only**, nothing on the frame thread. Sixteen tree lookups a cell instead of four:
  about +30 % job time 3 km up, about double from orbit, where nearly every job is a far tile. Step 2 adds
  nothing that shows over step 1 (one pass over a far chunk's quads).
- **GPU: within the runs' noise** (four look-table reads a covered far pixel).
- **Quads: +1 % 3 km up, +0.3 % from orbit** in step 2: cells that merged as one ground and are cut where their
  leaves differ. VRAM as before (874 MB). A tile is 1.2 KB larger (the leaves, a byte a column).
- A speckle number over the frame's middle (mean distance of a pixel from its 12-pixel box blur): 28.1 today,
  27.2 step 1, 28.2 step 2. It is ruled by relief shading, snow and cloud. Judge by the frames:
  `out/farcolour/two_colours_3000.png` (today, two colours), `two_colours_3000_zoom.png` (today, step 1,
  two colours) and `two_colours_orbit.png`.

## Next, if this is kept

- **The far ground by area too**: a far cell's ground block as the commonest of several points in it, as its
  leaves are. That is what the white dots need, and likely every biome edge seen from far. It costs a ground
  lookup a point, so measure it.
- The lying snow's rule (a lighter colour takes more) doubles any speckle under it: by the cell's mean, or after
  the mix's ground alone.
- The 16 lookups are the cost. The crowns of a cell could be counted from the tree spots once a tile instead
  of asked point by point.
- 255 kinds of leaves fit the quad's 8 bits (`blocks::Registry::cutouts`); a plant topped by something else has
  no far colour.
- The same stagger speckle is on any far block with seasons (grass under snow in autumn): not looked at.
- Levels 1 and 2 (2 and 4 m cells) keep today's raised canopy and stagger: a cell there is one tree.

To see it: `technoape.exe run=stand at=-0.708737,0.618796,-0.338797 yaw=-115.4 pitch=-87.4 eye=3000
time=2716113.9 seed=1337 planet=6144 farcolour=1 capture_ms=400 capture_w=1600 sheet=out/x.png`, or
`farcolour=1` on any run.
