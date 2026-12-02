# Far colour spike: what speckles a far forest, and does averaging cure it

First spike of `reports/Distant rendering and LOD options.md` (2026-11-30), on bug 2026-11-29_15-19-14
("lods are still ugly") and what ADR 0305 left open: the colour speckle of far forest.

**Question.** A far cell (8 m and up, `heights::FLAT_CANOPY`) is leaves or ground by four sample points, in the
colour of the highest crown found. Does colouring it by what its whole area holds remove the speckle, and what
does that cost a far tile?

**Answer: yes, in four steps, and no cause was the one expected.** Decision: ADR 0352,
`docs/decisions/streaming-and-meshing.md`, "A far cell by what its area holds". The leaves by area calm the forest; the white
dots were the ground's patches, cured by the ground by area (step 3), at no cost of its own. The code is in the
engine, on by default since ADR 0352 (`farcolour=0` the rules before), not in this folder.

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

Step 3 (2026-12-01), the far ground by area, which cured the white dots:

8. **The dots were the ground's patches, not biome edges.** A biome's ground is patched 3 m across by a roll
   (`data/biomes.toml`: a cold forest is 15 % snow, alpine 40 % stone, dry scrub 10 % dirt). A far cell took the
   patch its one point fell in, so 15 % of a cold forest's 8-64 m cells were all snow.
9. **A far cell's top is now its biome's commonest block** (`Biome::top_far`: the largest share, the ground's own
   on a tie; the snow line by height as before). That is what the commonest of many points in the cell comes to,
   with no point looked up: no noise read, no lookup added. The white dots are gone 3 km up and from orbit, and
   so are dry scrub's dirt dots; the forest's edge on the ice is one line.
10. **What it gave up:** the patches' share of the colour. A far cold forest's ground was all grass, far alpine
    ground under its snow line had no stone in it, and a level switch changed the land's mean colour.

Step 4 (2026-12-01), the patches' share as a colour:

11. **A far cell under no canopy carries its biome's next commonest block and that block's share**
    (`Biome::far_patch`, `Rows::far_code`: the block's place in a list of 15 and its share in sixteenths), in the
    byte that names the leaves of a covered cell, so no new bits. The shader mixes that block's one colour into
    the top's by the share (`canopy_mix`; its look row from row 256 on). Alpine is grass with 6/16 of stone,
    wetland half marsh grass, dry scrub a tenth dirt: a tint over the whole biome, no dots. In the 3 km view it
    shows as a slightly browner ring of scrub round the desert (`out/farcolour/patch_mix_zoom.png`: today, step
    3, step 4); this view holds no alpine or wetland, so those were not looked at.
12. **Only the column's own top block takes the byte** (`mesh::leaves_onto` compares the quad's block with the
    tile's): a roof built in a far wetland is not painted half marsh grass.
13. Limits: one patch a cell (dry scrub's 4 % of gravel is lost); a cell under any canopy carries leaves, not
    its patch (a cold forest's snow shows only in its clearings); a top that is a bed, a cone or the ice has none.

Step 5 (2026-12-02), the review and what was tried after:

14. **A fresh reviewer read steps 2 to 4**: no blocking finding. Answered: a quad took its column's byte whatever
    its cover (a block of the ground's kind built under a canopy read the leaves' place as a patch): now only the
    column's own top cell, cover and all; a ray's hit on a far forest cell bounced its ground's colour (snow white
    under a forest drawn green): now the same mix; tests tightened; the patches' list no longer built for tiles
    that do not use it.
15. **A raised canopy at the first flat level: built, filmed, taken out.** An 8 m cell under crowns stood one
    cell over its ground where the 16 m cell holding it was half under crowns (by that larger cell, so a forest
    rose together and tiles agreed on their shared columns; test and all). From 150 m and 400 m up it changed
    about 3,000 of 1.4 million pixels: at the default detail the 8 m level starts so far out that one cell is a
    pixel or two. The step the LOD report feared between the 4 m and the 8 m level is not what the eye meets.
16. **What the eye does meet from 150 to 400 m** is the band of levels 1 and 2: every tree a column of leaves from
    the ground to its crown's top, 2 or 4 m wide, flat-topped (`out/farcolour/canopy_k150_zoom.png`). Far colour
    does not touch it. That band's shape is the next thing to try, and a matter of taste.

Step 6 (2026-12-02), the trees of levels 1 and 2 (the developer: "those tree LODs are still quite ugly"):

17. **A far tree is its own blocks, counted into the larger cells.** The raised canopy made every tree of the
    2 m and 4 m levels a flat-topped prism of leaves from the ground to its crown's top, a 4 m one as wide as the
    widest of four points found: a forest of crystals. A far chunk is a grid of cells like a near one, and
    `generate` already stamps a tile's plant list into it at any level; only level 0 filled the list. Now levels
    1 and 2 fill it too: the level-0 trees' wood and leaves over a cell's columns, counted by layer of the larger
    cells, a cell where they are half full or more, or a quarter full of wood. The ground is not raised.
18. **What shows** (`out/farcolour/trees_150_zoom.png`, `trees_400_zoom.png`: pillars, then counted trees): crowns
    over air, brown trunks at 2 m (a birch's white one too), spruces dark and tapering; from 400 m a canopy of
    small blocks, no tall prisms. Past the 4 m level crowns are single floating cells, which reads as canopy but
    is thin on a ridge's skyline.
19. **The threshold matters.** A quarter full kept 1.56 times the trees' volume at 2 m (everything a block
    fatter); half full, with a quarter of wood enough for a trunk, keeps 1.22 at 2 m and 1.30 at 4 m. A tree
    that fills no cell keeps its fullest cell of leaves in the column its trunk stands in, or a small tree
    lying over four columns would vanish.
20. Cost, one run each on a shared PC: the mean job 1032 -> 1308 us 150 m up and 1459 -> 2174 us 400 m up, quads
    +4 %, GPU within noise. Worker threads only.
21. **Its review** (the same fresh reviewer): nothing blocking. Answered: the test now recounts every listed
    cell from the level-0 blocks (it checked totals only, and so missed that a lone tree's kept cell was named
    wood, not leaves: fixed); a trunk's lowest block in a cell it does not fill is a cell too, or some trunks
    stood a metre over the ground; a reed, its own trunk, counts as leaves, so two reeds no longer make a 2 m
    cube. Not answered: the ceiling's margin is not tested with the argument on (a tile over it raises it).

Two things step 2's rule changes besides: a plant whose top is not leaves (a cactus) no longer paints a far cell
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
| 3 km up | step 3, ground by area | see below | 1,069,050 | 6.6 - 6.7 |
| 10.6 km up | step 3, ground by area | 503, 644 (today, same hour: 254, 412) | 838,420 | 3.45 - 3.46 |
| 3 km up | step 4, patches' share | 707 | 1,070,053 | 6.7 |
| 10.6 km up | step 4, patches' share | 507 | 838,659 | 3.25 |

- **CPU: worker threads only**, nothing on the frame thread. Sixteen tree lookups a cell instead of four:
  about +30 % job time 3 km up, about double from orbit, where nearly every job is a far tile. Step 2 adds
  nothing that shows over step 1 (one pass over a far chunk's quads).
- **GPU: within the runs' noise** (four look-table reads a covered far pixel).
- **Quads: +1 % 3 km up, +0.3 % from orbit** in step 2: cells that merged as one ground and are cut where their
  leaves differ. VRAM as before (874 MB). A tile is 1.2 KB larger (the leaves, a byte a column).
- **Step 3 costs nothing of its own**: it reads no point. Its quads are fewer than step 2's (+0.7 % over today
  3 km up, +0.2 % from orbit: ground that is one block merges). Its job times were taken on a busier PC, today's
  rule by turns with it: from orbit still about double; 3 km up the runs spread too far to say (today 1261 and
  4414 us, step 3 718 and 1626 us).
- A speckle number over the frame's middle (mean distance of a pixel from its 12-pixel box blur): 28.1 today,
  27.2 step 1, 28.2 step 2, 25.6 step 3. It is ruled by relief shading, snow and cloud. Judge by the frames:
  `out/farcolour/far_ground_3000_zoom.png` and `far_ground_orbit.png` (today, two colours, ground by area),
  `two_colours_3000_zoom.png` (today, step 1, two colours).

## Next, if this is kept

- The patches' share under a canopy (finding 13), and a second patch a cell.
- A biome's edge is still one point a cell (a stair of cells, not dots): not seen to matter in these frames.
- The lying snow's rule (a lighter colour takes more) doubles any speckle under it: by the cell's mean, or after
  the mix's ground alone.
- The 16 lookups are the cost. The crowns of a cell could be counted from the tree spots once a tile instead
  of asked point by point.
- 255 kinds of leaves fit the quad's 8 bits (`blocks::Registry::cutouts`); a plant topped by something else has
  no far colour.
- The same stagger speckle is on any far block with seasons (grass under snow in autumn): not looked at.
- A far leaf cell is one flat colour: its painting with its holes as shade would make a far crown leafy (the
  renderer's `terrain_texel`). Where the 4 m level meets the flat 8 m one a forest still loses its thickness.
- The counted trees' job time: by tree, not by column (docs/perf-debt.md).

To see it: `technoape.exe run=stand at=-0.708737,0.618796,-0.338797 yaw=-115.4 pitch=-87.4 eye=3000
time=2716113.9 seed=1337 planet=6144 capture_ms=400 capture_w=1600 sheet=out/x.png`, and with `farcolour=0` for
the rules before.
