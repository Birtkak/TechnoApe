# Far colour spike: what speckles a far forest, and does averaging cure it

First spike of `reports/Distant rendering and LOD options.md` (2026-11-30), on bug 2026-11-29_15-19-14
("lods are still ugly") and what ADR 0305 left open: the colour speckle of far forest.

**Question.** A far cell (8 m and up, `heights::FLAT_CANOPY`) is leaves or ground by four sample points, in the
colour of the highest crown found. Does colouring it by what its whole area holds remove the speckle, and what
does that cost a far tile?

**Answer: yes in part, and the cause was not the one expected.** The code is in the engine behind
`farcolour=1` (off by default), not in this folder.

## What speckles a far forest, by experiment

Same view each time (`at=-0.708737,0.618796,-0.338797 eye=3000`, seed 1337, planet 6144), one rule changed
at a time, frames compared by eye and by number:

1. **Canopy cover alone: no visible change.** A cell that carries how many of 16 points lie under a crown, mixed
   leaf-to-meadow in the shader, changed almost nothing: in a closed forest the cover is full nearly everywhere.
   It matters only at a forest's edge and in open woodland on grass.
2. **The season's stagger is the largest cause.** The shader gives every level-0 column its own offset into the
   season (`stagger`, so trees turn one by one). A far cell reads the offset of its corner column, so while a
   season turns, each 8-64 m cell shows a different moment of it: the olive, yellow and brown salt and pepper of
   the bug's screenshot. A far cell holds many trees: its leaves are now the mean over the stagger's spread
   (four points of it, the eighths).
3. **The species picked a cell is the second cause.** "The highest crown of four points" flips between
   species cell by cell. The commonest leaves among the cell's 16 points flips less. The commonest in the whole
   tile is calmer still but wipes out the difference between kinds of forest: not taken.
4. **Left open: ground other than grass.** The shader knows one block a cell, so it can mix leaves only toward
   the meadow's colour. On snow, podzol or sand a cell is all leaves from a quarter of a canopy up, else all
   ground: the white dots of a snowy forest stay. Curing that needs two colours a cell (see Next).

## Numbers

`run=stand ... quick=1 capture_ms=400 capture_w=1600`, the `play` build, the PC shared with other sessions
(so the job times are rough: two runs each, one outlier of 5158 us left out).

| view | rule | far tile job, us (avg of all jobs) | quads | GPU p50, ms |
|---|---|---|---|---|
| 3 km up | four points (today) | 580 | 1,061,935 | 6.9 - 7.1 |
| 3 km up | `farcolour=1` | 732, 761 | 1,061,751 | 7.0 - 7.1 |
| 10.6 km up (the bug's view) | four points | 263, 269 | 836,716 | 3.46 |
| 10.6 km up | `farcolour=1` | 524, 612 | 836,517 | 3.58 - 3.60 |

- **CPU: worker threads only**, nothing on the frame thread. Sixteen tree lookups a cell instead of four:
  about +30 % job time 3 km up, about double from orbit, where nearly every job is a far tile.
- **GPU: within noise 3 km up, about +0.1 ms from orbit** (four look-table reads a far leaf pixel instead of one).
- **Memory and quads: unchanged** (the cover rides in a quad's bits 20-23, unused above level 0; the mesher is
  not touched: a cell's four high bits pass through `id_bits`).
- A speckle number over the frame's middle (mean distance of a pixel from its 12-pixel box blur) falls only
  from 28.1 to 27.2: it is ruled by relief shading, snow and cloud. Judge by the frames:
  `out/farcolour/before_after_3000.png`, and the four rules side by side in `out/farcolour/compare_3000.png`.

## Next, if this is kept

- **Two colours a far cell** (ground and leaves, mixed by cover) to cure the dots on snow and other ground:
  either the cover and a leaf index in a side array the mesher reads for top cells, or a small colour texture
  a far chunk (the report's third variant), which would also let quads merge across materials.
- The 16 lookups are the cost. The crowns of a cell could be counted from the tree spots once a tile instead
  of asked point by point.
- The same stagger speckle is on any far block with seasons (grass under snow in autumn): not looked at.
- Levels 1 and 2 (2 and 4 m cells) keep today's raised canopy and stagger: a cell there is one tree.

To see it: `technoape.exe run=stand at=-0.708737,0.618796,-0.338797 yaw=-115.4 pitch=-87.4 eye=3000
time=2716113.9 seed=1337 planet=6144 farcolour=1 capture_ms=400 capture_w=1600 sheet=out/x.png`, or
`farcolour=1` on any run.
