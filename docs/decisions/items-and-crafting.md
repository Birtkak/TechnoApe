# Items and crafting

Items, slots and piles, the inventory screens and their look, dropped and held items, tools, hand and grid crafting,
the crucible, bronze, block windows, plant fibre and the shader patterns of a block. What holds today. Numbers in
brackets are the ADRs (`archive/NNNN-*.md`) a decision came from; INDEX.md lists every number.

## The developer's calls

- Carrying is a hotbar of 9 and rows opened by a worn pack; a dug loose block falls as a pile on the ground, as in
  Minecraft [0074, from 0047]. Death drops everything at the spot on respawn, and the piles stay [0074, decided
  2026-11-13].
- The inventory opens with Tab; Q and E roll again [0075, decided 2026-11-13].
- The first tools come from the grid, not from knapping on a block (the developer, 2026-11-28: "Dont have the flint
  knapping a hard surface for a axe, just crafting table recipes"); a bit more flint early, by the rules that place
  it, no fake clutter; the ape carries two rows of nine without a pack, each pack a row more per tier [ADR 0288].
- A worn-out metal tool gives its stick back, a flint tool vanishes; bronze, not brass; no repair [0139].
- A tool wears one use an action, whatever it acts on (a cell dug, a body's cell broken, a hit, a prospect strike, a
  craft that keeps it); no wear by hardness (the developer, 2026-11-27, asked with by-hardness as the default) [0247].
- Crafting is a shaped grid: 2 x 2 in the inventory, 3 x 3 at a workbench (a placed, used block); a recipe viewer
  like "Just Enough Items" with Fill [0140, replacing the list of 0139].
- The first machine line runs on a water wheel (the steam engine after it), moves its items by chutes (belts later)
  and crushes ore (the developer, 2026-12-05, each asked with that as the recommendation) [0374].
- The viewer works as JEI's: an item's Recipes and its Uses on cards, paged, any item on a card clicked for its
  own (a right click its uses), Back to the card before [0240, the developer 2026-11-26: "have it be like the JEI mod"].
- The recipes in a window in the middle, as JEI's and GregTech's: rows of recipes to scroll, the stations that make
  them on its left, clicked for all they make; favourites on the left; JEI's keys [ADR 0278, the developer
  2026-11-28: "make our JEI more like how it works in mc with things like gregtech", "make everything basically fit
  more like JEI since they got the design completely right", "make it so u can favourite items on the left"].
- The crucible is one placed block with a plain window (in, fuel, out, heat); 1100 C top; a furnace works only the
  recipes its heat reaches; a furnace's top heat and recipes are data; moulds last forever; wood is fuel enough for
  copper [0141].
- Interacting with a block opens a window apart from the inventory; the recipe viewer sits docked on the right with
  an opaque background [0143].
- Inventory look: nicer UI, a character preview, a better creative menu; grass and the rest keep their real look in
  slots [0113].
- Dropped items always look like their real model; tools painted finer; item models have a size [0114].
- A cheap contact shadow for little things [0114, 2026-11-14]. Dropped tools larger [0114, 2026-11-14].
- When the hand is empty it shows the ape's own hand, as in Minecraft [0115].
- Grass and the other plants get a hit box, can be mined and give plant fibre (for cord and hafting) [0147].
- Block patterns: more of them, with coloured parts and sliders, designed on `tools/review/workbench.html` [0039].
- Q drops one of the stack in hand, Ctrl+Q the stack; food and seeds are never put down by the place button; the
  copper bucket is the one bucket, creative's V bucket tool is gone [draft, the developer 2026-11-29 and 2026-11-30].
- The arc furnace needs a cooling loop (water-cooled panels); the aluminium smelter is cooled by air [0515, the developer 2026-12-18].

## Items, slots and piles [0074]

- Items (`engine::items`, `data/items.toml`): every block is an item of the same id; other items have ids from
  `0x8000` up in the file's order. A row: `name`, `stack` (1-64), `look` (the block it is drawn as), `pack` (slots it
  opens when worn). Three packs: basket 9, hide pack 18, frame pack 27 (packs stack 1). Tests: names unique and not a
  block's, stack sizes in range, every look a block.
- Stack size: 64 by default; a block row's `stack` (1..64) sets it, rock, rubble, ore and gossan 16 [0074, amended
  0093].
- A stack is (item, n, payload: u64). A slot is `Option<Stack>`. The payload counts a tool's digs had (0 is new) [0110].
- The ape has `items::SLOTS` = 64 slots: 0-8 the hotbar, 9 the worn pack, 10-27 its own two rows, 28-54 the rows a
  pack opens (only as many as the pack holds are usable), 55..63 (`items::CRAFT_AT`) the crafting cells [0074, 0140,
  0288]. `give`, `count` and `take` keep to the first 55. Taking a pack off while its rows hold things is refused.
- The rule (`items::rule`): a move into an empty slot or onto the same item merges up to the stack size; onto another
  item, a whole stack swaps; anything else is refused. Every move is all or nothing.
- One message: `ToServer::Items { seq, from, to, n }`; a holder is the ape, a pile's cell, creative's grid (slot =
  item id; a stack put there is gone), the ground ahead (a throw), and a furnace (`Holder::Furnace(Block)`, 0141).
  The server checks reach (4 m to a pile), creative for the grid, and the rule, and answers `Done`.
- Piles: an air cell's 4 slots (`items::PILE_SLOTS`), kept in a `BTreeMap` by (body, face, cell). A survival dig of a
  loose block lays its drop where the block was, on the first floor below; a hammer's shape gathers its drops into as
  few piles as hold them, in the cells nearest the ape. A pile falls when the floor under it is dug; a laid pile falls
  at most 64 layers and floats where that ends. Every tick each living player takes what fits from the piles within
  1.5 m of its feet; a throw waits 2 s for its own thrower. Death lays all the ape carried at its feet on respawn.
  Nothing despawns. A pile belongs to an air cell and costs no tick time. (Rubble of a dug rock goes in the cell, not
  to a pile: 0093; also mining-and-digging.)
- Wire: `Inventory { creative, slots, water }` to the owner; `Piles(Vec<(cell, slots)>)` with the piles that changed
  this tick to everyone (every pile on join, split like edits; an empty list: gone). `Welcome` carries the items
  table's hash; a client with other data is refused.
- Saves: version 13 added every player's slots and every pile, with the items table by name (a loaded save's ids found
  by name; an unknown name refuses the save). A version 12 save's counts load into slots in block id order, what does
  not fit lying at the player's feet. A player whose slots do not fit is re-packed (`ape_fits`); a stack over its size
  loads split. A 37-slot save loads with 9 empty cells [0140]. Later versions of the save format: 15 and 16 for
  furnaces (below); see multiplayer-saves-and-data.md for the rest.
- The conservation law (fundamentals 4.8): the server keeps, per item, what digs, places, `/give` and creative's grid
  made or took; `item_ledger()` lists every item whose count over players and piles differs. The soak fails on the
  first one; its bots move, split, throw and take stacks at random. The state hash covers every slot and every pile.
- Pick-up looks at the 27 cells around each player, so a pile nobody is near costs one map entry and no tick time;
  the client draws piles within 64 m; a throw lands 2 m ahead. Items past the top layer are lost (shortcut; the soak's
  ledger would catch it). The littered-face benchmark of 100,000 piles is not built [0074].
- Things got before a player's name, or held by a client that left unnamed, are laid at its feet. A pile just over a
  cube face's edge is not picked up until the player steps across (shortcut).
- Bot commands: `slots` (JSON of what they hold), `move a b n`, `drop a n`, `take dx dy dz k a n`,
  `put a dx dy dz k n`, `grab <item> a n` (creative's grid); later `hold k`, `strike dx dy dz`, `craft [n]`,
  `use dx dy dz`, `close` [0110, 0140].
- `/give <thing>` gives one stack by default, at most 36 stacks; `_` reads as a space in names [0074, 0110].
- Left as shortcuts: tools' food day in the payload, containers as holders, vessels and the bucket as items, the
  planet's material ledger not seeing carried things, piles sent to every client instead of near ones, no float or
  sink in water for a pile, no right-click set-down.

## The inventory screens [0075]

- Tab opens and closes it (`Act::Inventory`, rebindable, `acts=` `inventory`); Esc closes it too. Tab still completes a
  command while the chat line is open. It is a `Menu` (the world runs on, the pointer is free). `settings.txt` version
  2: a version 1 file holding the built defaults (inventory on E, roll right on R) moves to the new ones; a key the
  player chose stays [0075].
- Click lifts a stack and puts it down (onto another item: swap); right click lifts half, or puts one; shift-click
  sends a stack across (hotbar to rows, rows to hotbar, a pile into the ape); a click outside with a stack lifted
  throws it.
- Creative: the hotbar and every block and item in a grid, 9 by 6 (`GRID_ROWS` 6 [0113]), scrolled by the wheel, with
  twelve categories and a search (the categories and the window's parts: 0424 below). A click takes a stack, right
  click one, shift-click a stack into the hotbar; a stack put onto the grid is gone.
- Middle click on a block in the world (`Act::Pick`, creative only): takes the hotbar slot that holds it, else a stack
  of it into the slot in hand.
- Prediction: the client applies a move to its own slots with the server's rule at once and keeps the server's
  `Inventory` back until every move it sent is answered; a pile's change comes with the server's answer.
- `hud::RECTS_MAX` is 32,768 rectangles (a full page of creative's grid is about 11,000).
- Off-screen `acts=`: `inventory`, `point:x:y`, `lclick`, `rclick`, `sclick`, `type:`, `back`, `view:<item>`, `fill`,
  `sslot:<k>`, `cast:<name>` [0075, 0140, 0141].
- Left as shortcuts: drag-spread, number keys sending to a slot, predicted piles, pack rows drawn as that pack.

### Three surfaces [0143]

- The inventory (Tab): the ape, the Pack slot with health and hunger, the pack's rows, the hotbar, "On the ground" and
  the 2 x 2 grid under the pile. Never a furnace's slots.
- A block's window (workbench, crucible): smaller, titled by the block's name, the block's own part on top, the pack
  rows and hotbar under it; no ape, pile or Pack slot. Click rules, shift-click across and the server's Close rules
  are the inventory's; no wire change.
- The recipe viewer: its own opaque panel docked at the right edge, the screen's full height, shown with the
  inventory and any block's window (creative's grid has none). The window is centred in the room left of it; at
  1280 x 720 and 1920 x 1080 neither is drawn smaller nor overlaps. Fill fills the open window's grid; at a crucible
  there is no grid and Fill is not shown, while furnace works are still listed.
- A new window kind adds a `Screen` variant, its arm in `top` (slots, boxes, width, height) and its drawing in
  `App::top_draw`. The layout test covers the five screens at four UI sizes.

### Creative's item viewer, a long list [0219, 2026-11-25]
The developer's call (bugs/2026-11-25_20-03-16: "no too many items menu on the right in creative"). Creative's grid
has the docked viewer too, titled ITEMS: every item whose name holds its search (the grid's own search field moved
there; while it is focused the grid shows what it finds), scrolled apart from the grid (the wheel over it); a click
lifts a stack and shows its recipe, a right click one, shift-click sends a stack into the slots, a stack held let go
over it is gone as over the grid. No Fill and no red cells in creative. On every screen the viewer's list fills the
screen's height over the recipe (7 rows at the least; 13 at 1920 x 1080), with a count at the title's right, a thin
scrollbar, and a tooltip on an item (its name and what a click does).
- Replaces: 0143's "creative's grid has none".

### Creative: categories listed in the data, a named list beside the grid, and the ape's column [0424, 0426, 2026-12-09]

The developer's call (218 blocks stood under "nature", and the clothes slots down the grid's side were not seen;
then, of nine bare icon tabs over the grid: "not the best", so the list and the items' split, 0426).
- `items::TABS` is nature, plants, rocks, ores, building, decoration, lights, machines (`BLOCK_TABS`, the blocks'),
  then tools, food, gear, materials (the items'). `data/items.toml`'s `[tabs]` table lists blocks and items by
  category, shown in the order written, after the category's derived ones. A block not listed is derived: lights
  if it gives light, ores if `data/minerals.toml` names it, rocks if it is a layer of `data/rocks.toml`, a rubble
  with what it fell from, else nature. An item not listed: tools if it has a `tool`, food if it `feeds`, gear if it
  is worn or carried on the body (`wear`, `pack`, `suit`, `steam`, `breathes`, `grapple`), else materials. A name
  that is no block or item to take, one listed twice and a category not in `TABS` are refused. A test refuses a
  block with a model left under nature, so a new made block must be listed.
- The categories are a list down the grid's left, a row an icon and its name (`TAB_ICONS` in
  `crates/client/src/inventory.rs`, an item of that category), the open one lit beside the accent's bar; the
  count of the open one (or of the search) stands under the grid's right end, and the grid's unfilled cells are
  drawn faint.
- The window is the inventory's shape: the ape with its clothes (2 x 2, warmth and armour beside them) over the
  Pack slot and the offhand, a column at the left; the categories; the grid over the rows carried (headed by the
  worn pack's name, or "Carried") and the hotbar. 978 px wide: with the ape's own two rows not drawn smaller at
  1280 x 720 (a worn pack's rows are, as before).
Replaces: 0075's six derived tabs and its `made` list.

## The look of the inventory [0113]

Client only (`crates/client`); behaviour and wire unchanged.

- One window for both modes (`inventory::layout`, pure, drives draw and click): the HUD's glass with the accent's
  corner brackets, a title row, cyan section headings, slots with a 1 px edge, a cyan edge under the pointer, the slot
  in hand framed in cyan, hotbar slots numbered 1-9, the world a little darker under it.
- Survival: the ape | the pack's rows over the hotbar | "On the ground". The ape stands on a dark inset with a soft
  shadow; under it the worn "Pack" slot with health and hunger as numbers. The rows' heading names the pack ("FRAME
  PACK - 27 SLOTS"). With no pack: "No pack worn" and a dim line. The window keeps its size (three rows' room and the
  ground column) so nothing jumps; "Nothing near" when no pile is in reach.
- Creative: the search is an always-visible field in the title row (a click opens search; it is still `tabs[SEARCH]`);
  six tabs, the open one solid cyan with dark ink; a 9 x 6 grid with a scrollbar thumb; "81 items" under it; a
  divider; the hotbar. An empty search says "Nothing named '<q>'". No ape in creative.
- Scale: `layout` gives a scale `k` (at most 1) that fits the window with an 8 px margin; the layout is in its own
  pixels on a canvas 1 / k as large, and the pointer is divided by k. The layout test runs at 213 x 120, 853 x 480,
  1280 x 720 and 1920 x 1080.
- Pictures of items (`crates/client/src/sprite.rs`, a pure CPU helper, made once per model load on the models'
  watcher thread, drawn as rects of one colour run each): orthographic, every visible voxel face and painted box face
  sampled into a depth buffer, shaded by its turn to a light from the upper left, fitted into n x n with a pixel
  margin. Slots 40 px; the view is `picture_view`: an upright item from its front, a flat one from 70 degrees above,
  a lump from three-quarters [0113, amended 0114]. The ape 176 px from 22 degrees round and 8 above. The face toward
  the eye is its own colour and the others no less than 0.75 [0114].
- `icon` uses: the model of the item's name, else the block's `model`, else the cube (`hud::cube`). A cutout block
  (leaves, shrub, reed) is its cube with the painting's empty texels left open, as in the world (`sprite::flat` is
  gone) [0113, amended 0114]. The cyan corner mark is left only on items drawn as a cube.
- A worn pack on the ape: a block of the pack's look colour behind and over the shoulders, wider the more rows it
  opens; its two straps are the dressed look's own (2026-12-23). The item in hand is drawn at its right hand.
- Tooltip: the name and a dim second line (a tool's "34 of 40 uses", a pack's "worn: opens 27 slots", a stack's "12 of
  64", creative's "stacks to 64"); it stands right of its slot (else left), its middle at the slot's, inside the panel
  [0113, amended 0114].
- Fine faces (32 x 32 paintings, ADR 0090): `gpu::painting` gives their first variant halved to 16 x 16 (`gpu::halve`);
  the hotbar's and the hand's cubes of those blocks show their painting. A fine face with fewer than four variants
  gives none.
- The hotbar shows the same pictures: `hud::layer` hands each filled slot's square to its caller, which draws through
  `App::look_of`; counts and wear stay the hotbar's [0114].
- A tool's slot shows a bar of its uses left (green to red) in the hotbar and the inventory in place of the count
  [0110].
- Left as shortcuts: a season's own painting is not drawn in a slot (summer's, tinted); the pack's place on the ape is
  by the ape model's proportions; icon work per frame is for the optimisation batch (`docs/perf-debt.md`).
- The inventory's cost row is in `docs/perf-debt.md` (GPU `screen` stage +0.22 ms).

## Dropped items and the model in hand [0114]

- A pile's stack is drawn as its model when the stack's item or block name is a loaded model; any other keeps the
  cube of its `look`. Past 64 m nothing; no count in the world. A pile's block is the block's own whole-cell look
  (`Look::Block`) shrunk to 0.2 m about the cell's middle and on the floor.
- Models are model instances in `Models::frame`, one per stack, from `piles::lay` (`crates/client/src/piles.rs`) each
  frame from `self.piles`. A model whose instances would pass `MAX_PIECES` (65,536) is left out whole for that frame.
- A standing item (rest bounds taller than wide) lies on its face (+z up); every other lies as it rests in its cell. It
  is centred on its corner of the cell, rests on the floor by its bounds, turned about up by the cell's hash plus 1.9
  rad a slot, and shrunk (`Lying::fit`) so its turned footprint stays inside its cell. All placement is in cells
  turned to metres by the cell's own half widths (`At::half`; a cell is 0.707 to 1 times as wide at a face's corner).
- A stack whose item row has `tool` lies at `TOOL_LYING` = 2 times its item size (the hand axe 42 cm long).
- Contact shadow (`piles::shade`): one flat square under each pile, one round all its stacks, darkening the floor's
  albedo in rings of whole ground texels (half the light at the middle, none at the edge), middle on the 32 a metre
  texel grid, half width the lying footprint's times 1.15 plus a texel, held inside its cell. None on a see-through
  floor (glass, leaves), over air or under water (the block below must be `BLOCKS.opaque` and `solid`, water asked 5
  cm up). It is in the fx buffer after the particles (`Fx::shades`) and drawn by `shade_pipeline` (multiply into the
  albedo's colour only; `vs_shade`, `fs_shade` in `shader.wgsl`); no setting. Clutter needs none (it is in the traced
  scene).
- Item size: a model's optional top-level `item = <metres a cell>` (0.05..1, refused by name outside), read by the hand
  and the pile; absent: 0.35 in hand (`models::ITEM_M`) and in a pile 0.35 for a voxel model, 1 for a painted-box one.
  Not written when absent. The hand axe `item = 0.3`, flint `item = 0.6` (clutter flint lying in the world stays
  19 cm).
- Painted boxes on the instance path (`Bx::pixel_quads`, `Bx::frame`): each painted box face pixel is a one-voxel quad
  of the model's own quads, empty pixels none, a plane flattened to 2 %; one extra part per box. `vs_model` and
  `fs_model` unchanged. A model with painted boxes whose `.png` is missing, unreadable or too small is refused like a
  refused `.toml` (a reload keeps the last good model with one stderr line; a first load draws it not). "Has a model"
  means at least one quad to draw (`drawn`); otherwise the item lies as its cube. Models are drawn within the shared
  `MAX_MQUADS` = 65,536; the first model over (file order) is dropped whole with one stderr line. Boxes over 63 px a
  side are not drawn on this path.
- In hand: a painted-box model is held by its rest bounds' middle; a flat one (height under 0.4 of its width: flint,
  the stick) is tipped 60 degrees (`Loaded::held`); a voxel model is held by its cell. Held light of torches:
  also see player-and-feel.md or the torch's own doc (0117).
- The Studio's model view copies the open model's `.png` beside its `studio.toml` (written as `studio.png.part`,
  renamed; handed over again on a change of the painting's modified time).
- Models are not traced: a lying model casts no real shadow.
- Open: flint's slot picture still reads as a slab (it needs repainting); a box quad per pixel is never merged
  (merge runs of one colour when quads grow tight).

## The bare hand and the swing [0115]

- An empty hand draws the figure's own arm: `data/models/ape.toml` part `arm_r` (and parts hung from it) as one more
  piece of the ape model on the instance path, placed in the eye's frame by `Models::frame` with
  `hand: Option<Hand>` (`Hand { item: Option<&str>, swing }`). With an item or block in hand the arm is not drawn.
- Pose constants in `models.rs`: `ARM_HAND`, `ARM_WAY`, `SWING_REACH`, `SWING_AIM`, `SWING_CHOP`. The hand's end is
  0.55 m ahead, 0.30 right, 0.30 down; the arm uses the ape's voxels (12.5 cm), 0.625 m long. It is drawn at the ape's
  rest pose (a clip never moves it in hand).
- One swing for everything held: `App::swung` starts a pulse of `SWING_S` = 0.25 s on a dig, a place, a knapping
  strike, a pick-up and every hit of a held survival dig (so it repeats). The HUD cube dips by its pixels; a model or
  the bare arm is thrust 45 % of the way toward a point on the look and chopped down 0.35 rad about the hand
  (`models::swing`, eased). Client only, no wire change.
- `frame.rs::hand_shown`: in play, no hammer or bucket up, no F3, not the title's world, not on the death screen (for a
  held item too). The pause menu and the inventory still show the hand.
- No bob for the arm or a model in hand; the zoom (C) grows it on screen (placed in metres).
- The arm is the part `arm_r` (1 x 5 x 2 voxels, the light hand at its bottom layer), drawn on the existing instance
  path in its own colours and lit as every model is: no new pipeline or shader; a pose in constants, not a `hand` clip,
  because the arm is placed in the eye's frame, not the body's. The swing strikes in toward the aim because a first
  try turned down about the shoulder took the arm out of the view for a third of the swing; a test holds the hand
  inside the view all the way. The arm is 12.5 x 25 cm thick, two plain slabs (painting its voxels is the cheap fix
  if it reads bare) [0115].
- Open: the arm's one piece is not counted in 0114's per-model reserve against `MAX_PIECES`; the rest pose is built
  twice a frame while the hand is empty (for the optimisation batch); in the first quarter second of a run the hand
  may strike once at spawn; holding the item in the visible hand is a later step [0115].

### The swing's numbers in a data file [0172, 2026-11-19]
The pose and swing constants of 0115 live in `data/hand.toml` (`seconds` 0.25, `snap` 2, `reach` 0.45, `aim` 1.4,
`chop` 0.35 rad, `arm_hand`, `arm_way`); the maths is `engine::hand` (`Hand::curve`, `Hand::turn`, `RANGES` with
`get`/`set` for the Studio's sliders), so the Studio reads and measures the same code the client draws by. The curve
is `sin(PI * (1 - (1 - x)^snap))`, x = age / seconds; `snap` 2 is 0115's curve. A value outside its range is refused
by name. Presentation only: the client reads the file again within a second of a change (`engine::hand::HAND`, a
`Live` it sets itself); the server never reads it and nothing goes on the wire. Behaviour at the shipped values is
unchanged.
Replaces: 0115's pose constants in `models.rs` and `SWING_S`/`models::swing`.

### The hand's hold: a block as its cube, a bob, and a swing for each action [0388, 2026-12-06]
- **A block in hand is its painted cube** (`models.rs` `held_block`/`held_cube`, the model `held:<block>`): a 16 x 16
  painting a face from the block's own top and side (the texture watcher's `gpu::painting`), a 16 x 16 x 16 box 0.5 m
  a side centred in its cell (`BLOCK_M`), drawn on the models path and lit where it is, at `BLOCK_HOLD` (0.55 m right,
  0.42 down) and `IN_HAND` 1.5: 0.375 m a side on screen, turned `block_yaw` 35 and `block_pitch` 25 degrees about its
  middle (the yaw first, then tipped to the eye, so it stands upright) so its top and two sides show. It is built only while that block is held (`Models::want_held`, `sync_held`:
  a cube or two, 1,536 quads each, after every file model and dressed look, dropped when another is held or the hand
  hides). Only a block with neither a painting nor a model keeps the HUD's flat cube (`hud::cube`, play.rs
  `flat_in_hand`); a painted one never shows it, the hand hidden or not. A block with a model of its own is drawn as
  that model as before. The offhand's block is its cube too, its place mirrored to the left.
- **The hand bobs, and the look lags on it** (data/hand.toml `bob_up` 0.012 m, `bob_side` 0.008, `bob_roll` 0.02 rad,
  `sway` 0.008 m a rad/s, `idle` 0.004 m over `idle_s` 4.2): its own share of the walk's rhythm (the body's step phase
  and pace, `Body::gait`, its rise the body's own `-cos(2 phi)` shape), rolled about the held thing's own middle, and
  its lag on the look's turning (eased); standing still, a resting breath. The "Head bob and sway" setting scales all
  of it as it scales the camera (0 holds the whole view still; the swing is not scaled and still happens).
- **A swing for each action** (`engine::hand::Swing` `Dig`/`Place`/`Strike`/`Take`/`Drop`, and the file's `[place]`,
  `[strike]`, `[take]`, `[drop]` tables, each number absent the dig's): a place pushes forward and lifts with the wrist
  turned the other way (0.2 s), a strike is a quick short chop (0.18 s), a pick-up reaches in and lifts (0.22 s), a drop
  flicks out (0.2 s). `App::swung(now, kind)` records it and `frame.rs` asks that action's curve; the arm and everything
  held share it. The HUD's fallback cube keeps its dip.
- A dig is 0115/0172's numbers, unchanged (a test holds `turn(Swing::Dig)` to the old matrix); the block's size, angle,
  bob and the action tables are new. The all-or-nothing "no bob for a model in hand" and one-swing-for-everything of
  0115 are replaced; the rest of 0115 stands (one arm, drawn at rest; no arm behind an item or block).

## Tools and knapping [0110]

- Data: `data/items.toml` has `[[material]]` rows (`speed` over 1 to 20, `grade` 1..4, `uses` 1..10000) and item fields
  `tool` (a kind of `blocks::TOOLS`: axe, pick, shovel, hammer, knife, or `"any"`), `head` (a material; a tool stacks
  by one), `knap = [item, strikes]`, and later `leaves` [0139]. `data/blocks.toml` has `tool` (every solid block),
  `grade` (0..4, default 0) and `later` (no tool of its grade exists yet). Refused at load with the row's name:
  unknown kind, material or knap target, a material named twice, a grade over 4, a grade or `later` on a loose block,
  a grade without a tool, a tool on a block that is not solid, a tool that stacks, a knap into itself.
- The server learns the hand by `ToServer::Hand(slot)`, sent on join and on each change of slot (slot 0 until told);
  `ToServer::Strike(cell)` is knapping. Two variants appended to `ToServer`; no save format change, the wear lives in
  the stack payload.
- Digging (survival only; `edit::dig_time_with`, server `edit` and `dig`, the client's `dig_step`, the bot's `dig`): a
  cell whose block's `tool` is the held tool's kind (or any, for the hand axe) takes `hardness / speed`; any other its
  bare-hand time. A block that is not loose drops itself when the tool takes it (`Tool::takes`: the kind and at least
  the grade); rock with rubble still leaves its rubble (also mining-and-digging.md). Each dug cell the tool fits costs
  one use (`items::wear`; a hammer's shape as many as it digs, stopping at the last). The last use leaves nothing (or
  the row's `leaves`), the ledger count goes down by one, the client plays `tool.break` and the `knap` chips (they take
  the worn item's `look`).
- Knapping (`Server::strike`): survival, alive, within reach, a knapping item in hand, hard rock there
  (`items::knaps`: the block's tool is pick and hands do not take it; not soil, wood, gravel, rubble, ice or coral). The
  server counts strikes per player and item; a strike sooner than `KNAP_WAIT_S` = 0.4 s after the last that counted
  does not count (the client waits 0.45 s); another item in hand starts again. At 4 strikes one flint goes and a hand
  axe comes: into the flint's slot when it empties, else where it fits, else at the feet; the ledger moves one flint to
  one hand axe. The client strikes on the place button over hard rock with a knapping item, plays `knap` (sound and
  chips) at once. `strike` sends `Hand` first. Only the striker sees and hears a strike.
- The hand axe: `tool = "any"` (every kind at grade 1), `head = "flint"`; flint `knap = ["hand axe", 4]`. Material
  flint: speed 2, grade 1, 40 uses. In hand `data/models/hand axe.toml` (voxels, 5 x 7 x 2), later painted (0114).
- Block tools: grasses, dirt, sand, snow, gravel, clay, mud, regolith, loose-ore gravels, bog iron, bauxite, gossan and
  every rubble need a shovel (grade 0); logs, bamboo, cactus, leaves an axe; shrub and reed a knife; stone, every rock,
  dolomite, altered rocks and the hard ores a pick (grade 1); ice, coral, glass and lamps (loose) a pick, grade 0;
  copper block a pick, grade 2 (copper's `later` dropped by 0139); iron-nickel a pick, grade 3, `later`.
- A tool taken up at the end of a bare-hand hold digs at once (shortcut in `Server::edit`). The knap count does not
  decay and is not tied to one rock.
- Open: slot pictures for tools beyond the cube, hafting (needs a process runner), the worn-away row of the material
  ledger for metals.

### The first minutes: the hand axe from the grid, more flint, two rows without a pack [ADR 0288, 2026-11-29]
- The developer's calls above. Early ages stay light (the fewest steps that read as real), since space makes them
  obsolete hours later.
- Knapping is retired: no `knap` field on an item row (an old one is refused as unknown), no strike count on the
  server, `ToServer::Strike` with a stone in hand does nothing. `Strike` stays for prospecting, the bow drill and the
  hoe. The hand axe is the grid recipe `["F", "L"]`, a flint over a loose stone (the stone that shapes it), by hand;
  it weighs what made it (3 kg). The hafted flint tools stay workbench recipes (ADR 0213). `items::knaps` is
  `items::hard_rock` (prospecting's rock), `KNAP_WAIT_S` is `STRIKE_WAIT_S` (the client's wait between strikes).
- Flint: every biome's flint weight in `data/biomes.toml` three times what it was (0.7 to 2.1, 1.05 to 3.15 per 100
  columns); the place rule (within 8 columns of water, or over limestone or marble, ADR 0097) unchanged. Within 60 m
  of the spawn on the test seeds 5, 11 and 23: 35, 39 and 15 flints before, 122, 111 and 35 after (the test's floor
  is 30). `technoape-server report=1` prints `near_the_spawn`: flint, loose stone and pebbles within 64 columns.
- Slots: `items::BASE_ROWS` = 18, the ape's own two rows at 10..27, a pack's rows after them (basket 9, hide pack 18,
  frame pack 27: a row more each tier, as before), `APE_SLOTS` 55, the grid's cells at 55..63, `SLOTS` 64. A save
  of 37 or 46 slots (before this) has 18 empty slots put in at 10: nothing moves out of its row or cell, nothing is
  lost. The state hash leaves the own rows out while they are empty, so a recording from before replays until a
  player's hotbar overflows or it moves into old slot numbers past the hotbar (`out/rec/` files from before; none is
  committed). The inventory screen keeps room for five rows; a block's window with a frame pack worn draws 1.4 % smaller at
  720 lines.
- The place button on a pick-up takes it with anything in hand that is no block and no bucket (flint, a stick, a tool,
  food: aimed at a thing, taking it wins over eating), not only with the hand empty (bugs/2026-11-28_22-27-27: with flint in hand it put the flint down there instead). The
  look-at panel names the pick-up or plant aimed at and what it gives, not the block it lies on
  (bugs/2026-11-28_22-26-44); the guide key opens its item's guide.
- Alternatives rejected: one flint alone making a hand axe (no stone to shape it reads less real); flint scattered
  wherever the ground is (the developer: no fake clutter).
- Replaces: 0110's knapping (its `knap` rows, `Server::strike`'s count, the client's knap target); 0074's slot
  numbers (37 ape slots, the grid at 37..45, 46 in all); 0144's "the place button only with the hand empty".

### A tool wears on a body's block as on the ground's [0247, 2026-11-27]
- A survival break of a rigid body's cell (`Server::body_edit`) with a tool that fits the block (`Tool::fits`) costs
  it one use (`items::wear`), as a dig of the ground's: the last leaves the row's `leaves`, the ledger books it worn
  away and `Event::Worn` plays the break. One use an action stays the rate everywhere (the developer's call above).

## Copper tools [0139]

- Materials and items: `[[material]] copper` (speed 4.0, grade 2, 160 uses, prospecting range 24 m; flint 16); items
  `copper ingot` (stack 64), five heads (stack 16: pick, axe, shovel head, knife blade, hammer head) and five tools
  (stack 1, `leaves = "stick"`). All look like the copper block until painted. `items::wear` leaves the row's `leaves`
  in the slot at the last use; the dig and the prospecting strike count it in the ledger. A worn flint tool vanishes.
- The copper hammer fits nothing (no block names `tool = "hammer"`): bare-hand speed, takes nothing bare hands do not,
  never wears, does not prospect (only pick and every-kind tools do). It waits for a use. The hand axe fits every
  block. The build hammer (ADR 0017) is a different thing.
- Head costs when cast: pick 2 ingots, axe 2, shovel 1, knife 1, hammer 3 (see the crucible).

## Crafting grid and workbench [0140]

- Recipes (`data/recipes.toml`, `engine::recipes`, compiled in): `name`, `grid` (rows, a letter a cell, a space empty),
  `key` (a letter's item or a list of alternatives), `out`. A pattern matches anywhere in the grid and mirrored left to
  right, every other cell empty. One item per cell per make. Refused at load with the row's name: an unknown item, a
  key letter unused, undefined or not one letter, ragged rows, over 3 x 3, an empty edge row or column, an amount of
  0, a name twice, an output among its inputs, two recipes one grid could match.
- A recipe needs the bench when wider or taller than 2 (`Recipe::bench`). No data recipe needs the bench yet except the
  crucible's (3 x 3 round an empty middle).
- Data recipes: `workbench` (2 x 2 of any of the six logs; 4 logs to 1; two flint over two logs since 0213), the five copper tools and five bronze tools
  (head above stick), `clay mould` (2 clay side by side), `crucible` (8 clay round an empty middle, at a workbench).
- The workbench (`data/blocks.toml` id 218): axe, loose, planks pattern in wood colours, hardness 2.5 s by hand,
  `window = "workbench"`. `blocks::WINDOWS` lists the windows a row may name; refused otherwise or on a block not solid
  or falling. Use: `Def::window` to the client's `use_target`/`use_block` to `ToServer::Use(Block)` to
  `Server::use_block`, which sets `Client::bench`.
- The place button's order: a block with a `window` within reach first (whatever is in hand), then a pick-up by its own
  faces (0144), then a drink (0145), then a sleeping place (0148); a strike needs hard rock, which no window block is.
  To place a block by a bench, aim at another face.
- Server-authoritative: the 2 x 2's cells always take moves; the other five only while `Server::at_bench` (the bench is
  still a workbench and within `BENCH_REACH` = 6 m of the feet; `crates/engine/src/items.rs`). `ToServer::Craft {
  recipe, n }` takes the grid's output; the server makes only when the cells hold the recipe of that name (a guard
  against a pending move). It matches the 3 x 3 at a bench, else the 2 x 2 alone. Each make takes one item from every
  full cell and gives the output into the usable slots, all or nothing; shift asks for `u16::MAX` and the server stops
  when the cells no longer match or the output has no room. The ledger moves each item. `ToServer::Use(Block)` and
  `ToServer::Close` are appended.
- Never lost: `Close`, a walk out of reach, a death (at once; `uncraft`, so it ends in the pile, 0148), a leave and a
  join put the cells into the usable slots, the rest at the feet. A save keeps what lies in the cells.
- Crafting by name as a make is gone (0139's list and Make column). Bot: fill cells with `move`, take with `craft [n]`,
  `use dx dy dz`, `close`.
- The screen: the grid beside the pile with an arrow and the output (what the cells match, its name under it); a click
  takes one, shift as many as the cells hold. The recipe viewer: a search field (click to type) over every item whose
  name holds it, recipes first; a click shows the recipe (the pattern in a 3 x 3 from its top left, a cell red when
  slots and cells hold none of its items, alternatives shown in turn), what it makes, "needs a workbench" or "by hand,
  2 x 2", and Fill. The viewer shows `VCOLS` x `VROWS` = 5 x 7 items (0143 said 5 x 6; 0140 said 11 x 2) and the wheel
  scrolls (checked in code: `crates/client/src/inventory.rs`). Fill (`inventory::fill_plan`) first moves what lies in a
  cell the pattern does not want back to the slots, then one wanted item into each pattern cell, all by ordinary
  `Items` moves; cells nothing was found for stay empty and red; with the 2 x 2 open and a bench recipe shown Fill is
  dim and the line says it needs a workbench. An item with no recipe says where it comes from when the data knows
  (knapped from, found digging, left by digging), else "no recipe".
- No prediction of the output (one server tick), no drag-to-spread over cells, Fill lays one make's worth. "Hold P to
  analyze" explainer is not built; its place is under Fill.

## The crucible [0141]

- The block `crucible` (`data/blocks.toml` id 219): `window = "crucible"`, loose, drawn by the furnace model; made at a
  workbench from eight clay round an empty middle. Right click opens it; anyone within `BENCH_REACH` may use it, and
  walking out closes it. Digging it lays everything it held as a pile at its cell.
- Slots: `furnace::SLOTS` = 5 [0141, amended 0142]: In (0), Fuel (1), Mould (2), Out (3), In2 (`furnace::IN2` = 4;
  appended so the first four keep their numbers). Server-authoritative; kept in the server's map `furnaces` beside the
  piles, keyed by the block's cell, reached as `Holder::Furnace(Block)`, counted by the items ledger, saved with the
  world. The fuel slot takes only fuel and the mould slot only moulds; the out slot only empties. It ticks while
  there is fire or heat above the air's and is dropped when idle and empty. Several players may share one crucible.
- Fire: a fuel is lit only when the fire is out and there is work; a lit fuel burns its full seconds (even after the
  work ends). Heat moves at `rise` C/s toward min(the fuel's heat, top) and falls at `fall` C/s to the air's heat
  (`furnace::AIR_C` 20 C, one constant). A work's seconds count only while the heat is at or above the work's heat.
- Rows in `data/recipes.toml`: `[[melt]]` (input to output), `[[cast]]` (input and a kept mould to output; needs a cast
  chosen in the window), `[[fuel]]`, `[[furnace]]`. Refused at load with the row's name: an unknown item, an amount of
  0, heat over `HEAT_MAX` 4000 C or seconds over `SECS_MAX` 600, a melt with a mould or a cast without one, a work
  that makes its own input, a name twice, two melts of one input, a fuel twice, a furnace on a block that does not
  open the window, rise or fall not over 0.
- Protocol (appended): `ToServer::Choose { at, cast }`; `ToClient::Furnace { at, f }` to those with it open, only when
  it changed; `ToClient::Fires` to everyone, so the model plays its `working` state (fire, smoke, sound, light).
- The window shows the slots, the fire's seconds left, the heat as a number and as a bar marked at the work's need,
  the work's arrow and percentage, and the row of casts to click. The viewer shows melts and casts "in a crucible, at
  1085 C" with a dim "No fill". Shift-click from the pack: fuel to Fuel, a mould to Mould, the rest to In (to the
  first In that holds the item or is empty, else the second).
- Numbers: crucible top 1100 C, rise 100 C/s, fall 25 C/s; stick 8 s at 700 C (too cool for copper); logs of any kind
  40 s at 1150 C; coal lump 80 s at 1300 C; copper melts to 1 ingot from 4 nuggets, 2 gravel, 1 malachite rubble or 1
  chalcopyrite rubble, 1085 C, 8 s; casts pick head 2 ingots, axe 2, shovel 1, knife 1, hammer 3, 1085 C, 5 s, clay
  mould kept; clay mould 2 clay side by side; crucible 8 clay round an empty middle.
- Save version 15 added furnaces (a 14 loads with none); version 16 gave a furnace five slots (a 15 loads with an
  empty fifth). The state hash of a world without furnaces is unchanged (furnaces hashed only when there are some).
  Cost: about 0.04 microseconds a burning crucible on the tick; no perf-debt row.
- Death only closes a crucible's window: its slots are the crucible's, not the ape's [0148].
- Open: the bloomery, blast furnace and kiln are each another `[[furnace]]` row and window plus rows (nothing built);
  nuggets and rubble smelt but the ore ledger never held that metal; one rubble gives one ingot (a crusher later should
  give more); the copper hammer head has no use; the air's heat is not the biome's.

### A mould a shape; the bloomery drawn [0323, 2026-12-01]
The developer's call: one clay mould a shape replaces the one clay mould and the cast chosen in the window. The
mould in the Mould slot is the shape; the metal in an In slot picks that mould's row (copper or bronze). Seven moulds;
clay laid out as the shape makes the raw one (`raw pick head mould`, ...), fired in a furnace's In (a `[[melt]]`,
500 C, 15 s: a campfire will do) into the mould, which weighs 1 kg. The patterns: by hand `hoe head mould` `["CC"]`, `shovel head mould` `["C", "C"]`, `knife blade
mould` `["C ", " C"]`, `axe head mould` `["CC", "C "]`, `hammer head mould` `["CC", "CC"]`; at a workbench `saw blade
mould` `["CCC"]`, `pick head mould` `["CCC", "C C"]`. They last forever, as before. The developer's call: the cast heads and blades stack 1, so a cast fills the Out slot
and the crucible casts one and stops until it is taken. A `[[cast]]` row has no `shape`;
two casts of one mould and input are refused. The window shows under the heat what the mould casts ("Casts copper
pick head: 2 copper ingot"), "Put in a mould" when ingots wait without one; the cast row of buttons, the act
`cast:<name>` and the bot's `cast` are gone. `Furnace.choice` and `ToServer::Choose` stay unread, so saves and the
wire keep their layout. `clay mould` is in `items::DELETED`: an old save's moulds load as empty slots (2 clay each).
The bloomery gets its model (`data/models/bloomery.toml`, `tools/box-models.py`): since 2026-12-25 in the shape of the developer's picture, a square
stack of clay brick in six courses, the upper two drawn in, a tapping hole at its foot and an open throat of charcoal, both glowing while it burns (before: a round shaft); its
`working` state plays fire, smoke, the furnace's sound and a light while it burns. The crucible's model redrawn: a
round pot in six courses (foot, belly, shoulder, neck, flared rim), molten copper in its mouth, two lugs, a pouring
lip and a blowpipe slanting into its foot. Each mould,
raw and fired, has a model, a clay slab hollowed to its head. The bloomery is 1.5 blocks tall (the developer's call;
shortcut: the top half stands in the cell over it, which stays free). The campfire is well filled: nine big stones of
several sizes, smaller ones piled on them out of line, two logs across the embers and five leaning in at their own
leans.
The developer's call: a model's painting has no size limit (was 128 px a side, ADR 0081), for big models (a drill of
5 x 5 x 5 blocks). A painted box is at most `models::MAX_BOX_PX` 255 px a side (its pixel grid is a `Quad`'s u8
corner); the client draws a box over 63 px (`vs_model`'s 6-bit corner) as tiles of `models::TILE` 63 px, each with
its own frame. `MAX_BOXES` 64 a model stands (192 since 0398).
Replaces: 0141's clay mould (2 clay side by side) and its cast chosen in the window; 0142's casts offered by shape.

### A furnace takes only what it can work; the crucible seen in the fire [0325, 2026-12-01]
The developer's call ("cannot put tin in a campfire without a crucible or dirt in a bloomery"; "make it seen in the
fire"). `furnace::fits` holds what is put in an input slot (In, the second In) to `Furnace::takes`: a work the furnace
can run with the slots as they would be after the move (its heat top, and a crucible's works only with one in it, then
no other) has it as input or second input; a mould put in casts there (`Furnace::casts`). Only what is put in (another
item, or more than lay there) is held to it, so what already lies there (a save, the crucible taken out beside tin)
may still be taken or moved out. The crucible goes in first, then the ore. The server refuses a move that breaks
it; the client's shift-click routes an item only to a slot that takes it. The wire: `ToClient::Pots(Vec<(Block,
bool)>)`, the last variant: the furnaces with a crucible in them, to everyone as the set changes (each furnace tick)
and every one on join. The client draws the crucible's model at 0.6 scale on the embers of each such fire
(`Models::set_pot`); a stand run shows it with `pot=1`.

### The crucible goes in the campfire [0324, 2026-12-01]
The developer's call ("more like Vintage Story"): the crucible is no longer a furnace block of its own. Five clay at a
workbench (`["C C", "CCC"]`) make a `raw crucible` (stack 4, its own model in wet clay), fired in a fire's In (a
`[[melt]]`, 500 C, 30 s) into the `crucible`: the block's item, carried or placed; placed it only stands (no
`window`, no `[[furnace]]` row; its model is the empty pot, without the blowpipe and the molten copper). A furnace
has a sixth slot, `furnace::CRUCIBLE`; a `[[furnace]]` row names the crucible it takes and the top it then holds to
(`crucible = ["crucible", 1100]`, the campfire alone: the fire banked round the pot). A `[[melt]]` with `crucible =
true` (the copper, tin and bronze melts) and every `[[cast]]` is worked only with a crucible in that slot, and then
nothing else is (no meat cooks in the pot, no log chars). The window: the campfire shows In, Fuel, Out and the
Crucible slot under Out; a crucible in it opens the second In and the Mould slot under it; the bloomery shows In,
Fuel and Out (iron needs no crucible). The recipe viewer files the crucible's works under one tab, "Crucible in a
campfire, to 1100 C", the crucible and the campfire its stations. Saves: a furnace's five slots load as six (the
crucible's empty); a crucible block placed before it is no furnace now: the server lays what it held beside it as
a pile, as for any furnace whose block is gone. The bloomery's casts and copper are gone (it
had them by heat alone). The crucible is drawn in the fire since 0325. A slot that holds something always shows (the
second In and the Mould with no crucible, from a save before this or the crucible taken out), so nothing is out of
reach; a furnace that takes no crucible refuses one in its slot (`furnace::fits` is given the crucible it takes).
Shortcut: the crucible, no longer made at the grid, weighs its block's cell by density (2600 kg) and the raw crucible
its five clay, so a firing books the difference as the fire's; a `mass` for the crucible when weights matter.
Replaces: 0141's crucible as a furnace block (eight clay at a workbench, its own window and 1100 C fire).

### The cooking fire [0251, 2026-11-27]
- The developer's call (2026-11-27): a ring of stones round a few sticks, made by hand, a placed block, flames and
  smoke while it burns. Block `campfire` (id 248): two loose stones and two sticks crossed in the 2 x 2 grid; its
  model `data/models/campfire.toml` (eight stones round embers, four sticks; `working` plays fire, smoke, the
  furnace's sound and a warm light), drawn by `tools/paint_clutter.py`.
- It is a furnace (`[[furnace]] block = "campfire"`: top 600 C, rise 60, fall 30) and opens the crucible's window. A
  furnace row's new `open = true` makes an open fire: its fuel burns with or without work (a closed furnace still
  lights only for work), for warmth and light.
- Cooking is a `melt` row: raw meat to `cooked meat` at 150 C in 15 s, in any furnace whose top reaches it. Cooked
  meat feeds 6, raw 3 (needs.md: cooked about twice).
- Its heat in the heat code: `World::fires` holds the furnaces burning now (the server rebuilds it from its furnaces
  every tick; a client keeps it from `ToClient::Fires`, no wire change). A felt-temperature ray (`World::ray`) that
  meets a burning open fire's cell sees it at the furnace's top with emissivity `FLAME_EPS` 0.3 (a thin flame
  filling little of its cell): 10 C air feels 36.5 C two metres off, unchanged ten off.
- A bed of leaves beside a cooking fire, lit or not (a hearth: one burnt out by morning keeps the home), is a
  sleeping place as beside a torch (replaces 0145's torch-only shortcut).
- Open: lighting by hand (it burns as soon as fuel goes in); the flame's heat by the fire's own heat, not its top;
  heat to the air (warmth, needs step 5, and the air grid's); rain putting it out (crafting.md); fire spreading.

### Fires need a light: tinder and the bow drill [ADR 0283, 2026-11-28]
- The developer's ask: "tinder and a spark to light a fire" (progression.md: fire is "sticks, tinder and a spark"),
  kept light (the developer, 2026-11-28: no Vintage Story mechanics the climb to space soon makes obsolete): one
  right click, no hold, no wear rule of its own, no extra steps.
- A furnace (campfire, crucible, later the bloomery) lights fuel only while lit: `Furnace::lit` is burning, or its
  heat still above the air's 20 C (embers: fuel put in then catches). Burnt out and cold it is out. No new field:
  a furnace saved burning (from before) is lit and carries on; save format and wire unchanged.
- `tinder`: two plant fibre side by side, by hand; also a fuel (3 s, 400 C) so it may lie in the fuel slot.
  `bow drill`: three sticks and a plant fibre (`["RS", "SS"]`), by hand; a tool of the new kind `fire` (no block
  names it, so it digs nothing faster and wears on no dig), material `drill wood`, 20 uses.
- The light is `ToServer::Strike` with the drill in hand on a furnace within `BENCH_REACH` (no new message; a bot's
  `hold k` and `strike`): with a tinder in the fuel slot (it burns first) or in the pack (one used) it lights the
  next fuel at once (`Furnace::kindle`: fuel there, unlit, and work unless an open fire); the drill wears a use
  (none in creative). Otherwise nothing is used. The client's right click with the drill strikes before the window
  opens, with sparks and the knap sound.
- Alternatives rejected: a held 2 s light (the developer's narrowing); a lit flag on the furnace (the heat already
  says it). Left out: the fire striker (flint on pyrite or iron) entirely: no pyrite in `data/minerals.toml`, and
  the drill is enough until space makes it moot.
- Replaces: 0251's "it burns as soon as fuel goes in" (its Open's "lighting by hand").

### Charcoal and iron from the bloomery [ADR 0284, 2026-11-28]
- The developer's call (2026-11-28): "we cannot spend time on vintage story mechanics when we go to space a couple
  hours later making the early forms completely obsolete", and "lets have iron just come out the bloomery like fine
  ingots". So one action, one output: no charcoal pile or clamp, no bloom to hammer, no bellows to work.
- Charcoal: a log of any kind in a lit furnace's input chars at 400 C in 20 s into 2 `charcoal` (0.5 kg each:
  a work may lose matter). It is an ordinary melt row a kind of log, so the campfire, the crucible and the
  bloomery all do it with no new code. Charcoal is a fuel of 30 s at 1450 C, the only one past 1400 C (coal
  stays 1300 C): it is why charcoal is made.
- Alternatives rejected: a charcoal clamp or pit of stacked logs covered in earth (a multiblock and a wait in the
  world, the Vintage Story kind of step); logs burning down to charcoal as fuel (every fire would then leave it).
- The bloomery: block id 250, a closed `[[furnace]]` row (top 1400 C, rise 80, fall 25) with the crucible's window
  (In, Mould, Fuel, Out; no new window code), `["CCC", "S S", "SSS"]` of clay and loose stone at a workbench.
  Lit with the bow drill as every furnace (ADR 0283). Drawn as a brick cube until it has a model. Like every
  furnace it also works what is cooler (copper, casts, charcoal).
- Iron: 1 bog iron, 1 hematite rubble or 4 iron pebbles melt to 1 `iron ingot` at 1400 C in 10 s, so on charcoal
  only (log 1150 C, coal 1300 C fall short; the crucible is held to 1100 C). Counts as copper's. Ingots straight
  out: no bloom, no hammering, no bellows.
- Iron tools: iron does not melt at 1400 C (1538 C), so nothing is cast; ingots over sticks at the workbench make
  the whole tool: pick 3 ingots, axe 3, shovel 1, knife 2, hammer 5. Material `iron`: speed 6.5, grade 3, 800
  uses, prospect 40 (bronze 5.0, 2, 400, 32).
- The call at review (2026-11-28): an iron pick does not dig the lower mantle or the core. Bridgmanite and
  iron-nickel go up to grade 4 and keep `later`: core mining is a late megaproject, and draining the core
  weakens the planet's field.
- Replaces: progression.md's and crafting.md's bloom to hammer and shaft bellows (the design docs are amended).
- Open: steel and the blast furnace (1600 C); the bloomery's model.

### Bog iron gives nuggets, iron tools last 1600 uses (ADR 0749, 2026-12-26)
The developer, 2026-12-26: "i think iron bog should give nuggets. are ingots not too OP", "give iron tools 1600 uses".
- 1 bog iron melts into 3 `iron nugget` at 1400 C in 2 s; 9 nuggets make an ingot at the workbench or in the bloomery (5 s), an ingot splits
  into 9 by hand, as copper's. So 3 bog iron an ingot: hematite (1) and iron pebbles (4 bits off the ground) stay the better finds.
- Material `iron`: 1600 uses (800 before). Material `steel`: 3200 (1600 before), so that it still lasts twice as long, and `star iron`:
  4800 (2400 before), so that the rarer one still outlasts steel (taste defaults, not the developer's word).
Replaces: 0284's 1 bog iron an ingot and its 800 uses, 0402's 1600 uses of steel.

### Items weigh their matter [0256, 2026-11-27]
- Every item has a mass, kg (`recipes::mass`, built with the recipes). A block item is its whole cell (density x
  1 m3, the density by its sound: stone 2600, dirt 1500, dust 1600, glass 2500, grass 1300, plant 200, metal 7800,
  wood 600), unless a recipe makes it. An item row gives `mass` (a stick 0.5, flint 1, an ingot 1). What a grid
  recipe or a cast makes weighs what it takes, a kept tool not, and a full bucket weighs its bucket (the fluid is in
  the water's ledger). So a grid and a cast keep matter exactly. A melt, knapping and a worn tool's `leaves` may only
  lose matter: a row that would make it is refused at load. Every item weighing something is checked by a test of
  the shipped data, so a few rows still parse alone.
- The server's matter ledger (`Server::matter`) is what every item held or lying weighs, plus what left the items,
  booked by cause in `matter_out`: "fire" (a furnace's burnt fuel and its melts' slag, from its slots' change),
  "worn" (a tool's wear, a grid's kept saw), "chips" (knapping) and "eaten". Crafting, melting, casting, knapping,
  eating, dropping and taking keep it. A dig, a pick-up, a kill or /give adds what came in, and creative's grid takes
  what goes into it. It is not saved: like the items' ledger it starts again at a load.
- The developer's call (2026-11-27, option A of three): what leaves the items is booked, not placed (no ash, slag
  or chips as items in the world), and a block item stays its whole cell. Rejected for now: losses as items (ash
  and slag in the furnace's out slot, chips on the ground); a block item as a hand-sized piece. An ore weighs its
  rock.

### The wooden chest [0261, 2026-11-27]
- The developer's call (2026-11-27): a wooden chest of 18 slots, two rows of nine, made from wood, opening in the
  block window as the furnace does. Block `chest` (id 249): eight planks round an empty middle at a workbench; an
  axe's, loose (hands take it back). Its model `data/models/chest.toml` (a plank box, a lid, two copper bands, a hasp),
  drawn by `tools/paint_clutter.py`.
- A new window kind `chest` (`blocks::WINDOWS`) and holder `Holder::Chest(Block)`, with `items::CHEST_SLOTS` = 18.
  The server keeps `chests` (only those that hold something) by cell. The place button within `BENCH_REACH` opens
  it, and `ToClient::Chest { at, slots }` tells its player the slots on opening and on every tick they change. A
  chest whose block is gone (dug, replaced) lays what it held there, as a furnace does. The items' and matter's
  ledgers count what it holds.
- On disk (no new version): a chest's slots go in the save's `held.piles` list, told apart from a pile by their
  length (18, a pile's 4). So the save's layout and version 22 stay as they were; an older build would refuse a
  save holding a chest. Rejected: a version 23 with its own list (a copy of the whole save layout to read a 22).
- The client: the chest's window is its two rows over the hotbar and pack (no crafting grid, no Fill), and
  shift-click from the ape sends a stack into it (the first of the same item with room, else the first empty).
  Bots `put`/`take` by its cell, as at a furnace.
- Open: a lock or an owner (anyone within reach may use it); a chest wider than one block; carrying a chest with
  its contents.

## Tin and bronze [0142]

- A second input slot on every furnace (`furnace::IN2` = 4). A `[[melt]]` may carry `with = [item, n]`: both stacks are
  needed, one in each input slot, either order, taking exactly both amounts. A work with `with` runs only with both
  input slots full; a work of one input (melt or cast) runs only while the other input slot is empty.
- At load: no two melts of one input or of one pair (either order), `with` only on a melt and not its own first input,
  a cast names a `shape` and a melt none, no two casts of one shape and input.
- Casts are by shape: `[[cast]]` has `shape`; the window offers `Recipes::shapes(top)`, the first row of each shape; the
  metal in the input slot picks the row that runs. `Choose` and `Furnace::choice` still name a cast row, and an old
  `Choose { cast: "cast pick head" }` means "the pick head" for whatever metal is in.
- Numbers: tin melts from 4 tin pebbles, 2 tin gravel or 1 cassiterite rubble to 1 tin ingot, 232 C, 4 s; bronze is 3
  copper ingots with 1 tin ingot to 4 bronze ingots, 1085 C, 12 s; bronze casts use copper's ingot counts at 950 C,
  5 s, clay mould; bronze tools speed 5.0, grade 2, 400 uses, prospect 32 m (`[[material]] bronze`).
- Wire: `ToClient::Furnace` carries five slots; `ToServer::Choose` unchanged, so old recordings play.
- Shortcuts: bronze's items are drawn with `look = "copper"`, the tin ingot as cassiterite, until painted; the bronze
  hammer has no use yet.

## Plant fibre [0147]

- Small plants (clutter rows of kind `plant`, ADR 0091) are hit by a box: the middle of the cell, 0.35 m each way of
  its middle (`PLANT_BOX`), from the ground up to the top of its painting's planes. It does not follow the hashed shift
  or the sway; the outline goes on the box.
- Aim: `clutter::thing_at` asks a cell for the pick-up lying there (not taken); with none, for the plant growing there
  at the Vegetation that is drawn (the client's setting; the server uses the highest, a lower setting's plants being a
  subset). `clutter::aim_thing` tests `thing_faces`, a plant's six box faces.
- Left click cuts a plant, whatever is in hand; what it gives falls to the ground [0457]. The right click does not pick up a plant (a reed
  by the water still lets you drink). Every plant drawn can be cut: every
  row gives something [0376], and none stands on a column that holds a pick-up that gives something, in any season
  (plants-and-creatures.md, Every plant drawn can be cut).
- Wire: the same `ToServer::Take { seq, at }`. The server checks reach, finds no pick-up, finds the plant, lays what it
  gives on the ground [0457] and writes the cell as air: a plain edit sent to every client at once (not through the tick's
  changes, so no water is regapped). A bot's `pick dx dy dz` cuts a plant the same way. No wire or save change.
- Data: `gives` on a plant row (none if left out). Short grass and fern give 1 `plant fibre`; tall grass and reeds 2.
  A data test holds every `gives` to an item of `data/items.toml`. New item `plant fibre` with a draft model
  (`data/models/plant fibre.*` by `tools/paint_clutter.py`, listed in `data/drafts.txt`). No recipe takes it yet
  (`crafting.md` names it for cord and hafting).
- Open (the developer's calls still unanswered): a cut plant never grows back (and clears a decoration on its column);
  each cut is one air edit in the save without bound; whether a cut should need a tool or give more with a knife;
  whether the outline should follow the planes; the client's season clock may differ from the server's at a half-season
  boundary (the Take is refused).

### Flint tools, the saw, planks, furniture and doors [0213, 2026-11-25]
The developer's call (2026-11-25), so survival can be played from the first minute:
- The workbench is two `flint` over two logs (any of the six), by hand (`["FF", "LL"]`); four logs make nothing.
- Hafted flint tools: material `hafted flint` (speed 3, grade 1, 100 uses, prospects 16 m; the hand axe's `flint` is 2,
  1, 40), each leaves its stick. Flint pick `["FFF", " R ", " S "]`, axe `["FF", "FR", " S"]`, shovel
  `["F", "R", "S"]` at the bench (R plant fibre, the binding 0147 left open); flint knife `["F", "S"]` by hand.
- The copper saw: `cast saw blade` (2 copper ingots in the clay mould) and the blade above a stick. Tool kind `saw`
  joins `blocks::TOOLS`; no block names it, so it digs as bare hands and never wears there (as the hammer).
- `keep` on a recipe: the letters whose item stays in its cell; a tool there is worn a use a make
  (`items::wear`), one worn away counts as taken and its `leaves` as given (`recipes::make` returns both; the server's
  ledger moves them). Recipe `planks`: the saw above a log, 4 planks a cut, by hand.
- Blocks 241-245: `planks` (planks pattern, axe, loose), `chair` (`["P ", "PP", "PP"]`), `table` (`["PPP", "P P"]`),
  `door` (`["PP", "PP", "PP"]`, 2 doors), `open door`; the furniture at the bench. Each a draft model by
  `tools/paint_clutter.py` and collides as a whole block.
- Doors: a block's `opens` names its twin, which must name it back (refused otherwise, or with a `window`); `drops`
  names what a dig gives in its place (the open door gives the door). The place button on one within `BENCH_REACH`
  (`use_target`, no window opens) sends `ToServer::Use`; `Server::swing` turns it and the cells of the same block
  straight over and under it into the twin, plain edits to everyone, and refuses to shut a solid twin on a player.
  The open door is not solid (walked through) and is aimed at by its model, as the torch.
- No wire or save change: new rows and fields only (old saves have none of the blocks).
Open: models do not turn, so every door's panel lies along its cell's x at the -z edge, swung open along z; a placed
door should face the placer (a facing per cell, or turned twins). A two-high door shows a knob in each cell. The saw's
cut by hand is a stand-in for `crafting.md`'s saw on a shaft.

### Twigs lie on the ground, a saw makes the sticks (ADR 0594, 2026-12-23)
The developer's call: "make our current sticks called twigs. and then have a stick recipe if u use a saw on planks", so
sticks can be made in number.
- `twig` is what clutter gives and what a flint tool leaves; `stick` comes only from planks: recipe `sticks`, the copper saw over
  planks, 4 a plank, by hand in the 2 x 2; the sawmill's `saw planks` gives the same. 4 is a taste default (16 a log).
- Every recipe that took a stick takes either (`["twig", "stick"]`), so nobody waits for a saw. A twig is named first: it is
  what costs are counted in and what the viewer starts with.
- Old saves: `stick` keeps its name, so sticks already carried stay sticks. Alternative rejected: the old item shown under
  another name than its saved one, two names for one thing everywhere for a difference no recipe sees.
- A stick burns a sixteenth of a log's energy (2.3 MJ), a twig what the stick did (7.4 MJ): sawing makes no heat.
- A grid that keeps a tool may weigh less out than in (sawdust): a plank is a quarter of a cell of wood, four sticks 2 kg.
- Known limits: a sawmill fed planks and logs from one chest now saws both (a sorter keeps the planks); an assembler makes a batch of
  twigs or of sticks, not of both, so a few twigs left in it want taking out by hand, as with two kinds of log.
- The wire's version goes up: two items share neither id nor meaning with an older game's.

### The wooden door is one item, two blocks high [0215, 2026-11-25]
Bug 2026-11-25_20-00-42: a door should be one thing two blocks high, as a player knows doors. The item and block
`door` is renamed `wooden door` (`was = ["door"]`, `open door` likewise, so old saves keep theirs); a block row's new
`above` names the block placed with it in the cell over (`wooden door top`, `open wooden door top`, ids 246 and 247,
each `drops` the wooden door and not in the creative tabs). Placing it needs the cell over empty of blocks and players
(refused otherwise); a dig of either half clears the other and drops one door; the place button swings both halves
into their `opens` twins as one. The recipe makes 1 (`["PP", "PP", "PP"]`). Old saves' one-high doors stay one high
and swing alone. The top is drawn with the same draft model, knob and all, until it gets its own (art).
Alternatives rejected: one block of 1 x 2 cells as a shape (models and collision are per cell; a pair of rows is the
least change). Open: a falling block that knocks one half out leaves the other (rare; a check in the fall could take it).

### Real buckets: copper, water only [0217, 2026-11-26]
Bug 2026-11-25_20-17-58: survival needs a bucket that is an item, to take a fluid and pour it elsewhere. A `bucket`
is made at the workbench from 3 copper ingots (`["I I", " I "]`): copper is the first metal (progression.md) and a
bucket is hammered sheet, not cast. In hand, the place button on a fluid takes up to a block of it (`liquid::U`) out
of the liquid sim into the full bucket of that fluid (a shallow cell fills it part way; the units it holds are kept
in the stack's payload, and the water ledger counts them); the place button on a face with a full one pours its
units into the cell there, where they flow as any water. The server decides both (`ToServer::Bucket`). Items are
data: an empty bucket names the heat its metal `melts` at, a full one its fluid and the empty one (`full`). A fluid
that pours at or over the empty one's `melts` may have no full row (refused at load), and taking it is refused with
a chat line: the copper bucket holds no lava (copper melts at 1085 C, lava pours at 1150 C), so lava waits for a
metal or a ceramic that survives it. Survival's invisible V bucket no longer scoops (only pours what an old save
held); creative's is unchanged. A full bucket from `/give` holds nothing: poured, it is an empty bucket again. One thrown onto creative's grid books its water as removed.
Alternatives rejected: whole blocks only (a spread sea is under a block deep almost everywhere, so it was refused
nearly always); a wooden bucket (no plank work is watertight yet). Open: a bucket's look (drawn as copper and as ice).

### Dropping, putting down and the one bucket [0308, 2026-11-30]
The developer's calls, from the F9 reports of 2026-11-29 and their word of 2026-11-30. Q drops one of the hotbar
slot in hand on the ground, as the inventory's throw (`Holder::Ground`), with Sprint's key held (Left Ctrl) the whole
stack; Q still rolls the body in free flight, where it drops nothing (bugs/2026-11-29_15-07-59). The place button puts
down as a pile only a thing that is no block, no tool, no food (`feeds`) and no crop's seed (`crop`): food is eaten or
planted, never laid on the ground (bugs/2026-11-29_15-24-53). The copper bucket in hand keeps its own rule in creative
too (bugs/2026-11-29_15-13-57); creative's invisible V bucket tool and its key are gone ("remove the creative bucket
tool"), so the copper bucket is the one bucket. The server's creative pour from an empty hand stays for the `pour=`
stand runs and `run=sim`, its fluid chosen by `/fluid`; what an old save's V bucket held stays booked to its player.
Replaces: 0217's "Survival's invisible V bucket ... creative's is unchanged"; 0020's bucket key.

### The place button puts nothing down; the build hammer's key is creative's; shift-click feeds a fire logs (ADR 0699, 2026-12-25)
The developer's reports of 2026-12-25. The place button no longer lays the thing in hand on the ground ("remove when i right click with
items it drops them"): Q alone drops. The build hammer (H) is a creative tool: in survival its key hid the hand
and blocked uses, which looked like a bug that came and went (the journal's key is next to it). A shift-click
sends a thing that is both fuel and what the fire works alone (logs to charcoal, a coal lump to coke) to the work once the fire burns
or has fuel, and to the fuel before that; charcoal goes to the fuel as before.
Replaces: 0308's "the place button puts down as a pile only a thing that is no block, no tool, no food and no crop's seed".

### Tooltip lines in the data, the item viewer's width a setting [0234, 2026-11-26]
A row of `data/items.toml` or `data/blocks.toml` may carry `tip = ["line", "colour: line"]`: drawn under the
name in an inventory's tooltip, above what the slot says (uses, stack); a line whose text before its first colon
is one of `engine::items::TIP_COLOURS` (grey, white, green, red, yellow, gold, blue, purple) is drawn in that colour
without the prefix, any other line plain grey and whole (bugs/2026-11-26_14-45-38: room for descriptions and stats).
Creative's screen shows the worn Pack slot right of its hotbar and the pack's rows between the grid and the hotbar.
The item viewer holds `item_list_columns` items a row (4 to 12, default 8, the Accessibility page; it was 5), set
by dragging the grip on its left edge too, and never more than fit beside the window (bugs/2026-11-26_15-02-59).
The look-at panel names a creature aimed at with its health left and most: worked out on the client from
`Animal::hurt` and `data/creatures.toml`'s `health` (`max - hurt * max / 255`, exact for any most up to 255), so
the wire carries nothing new (bugs/2026-11-26_14-58-51).
The inventory screens fade in rising 14 px over 0.16 s (on screen; off screen whole, so scripted pictures repeat), headings ruled across their section, a hovered icon a little larger, a tooltip edged in its first coloured line's colour, a creature's health bar green, amber under 60 %, red under 30 % (the developer, 2026-11-26: "even better and sexier").
Alternatives rejected: Minecraft's `§` codes (unreadable in TOML); a health byte on `Animal` (the share already
gives it whole).

## The viewer as JEI's [0240, 2026-11-26]
The recipe viewer shows cards, as the JEI mod does (the developer: "have it be like the JEI mod"). An item's
**Recipes** are every way it is made (its grid recipes, then every furnace work giving it: copper ingot's four
melts); its **Uses** every recipe taking it in (a grid cell, a work's metal or second metal, its mould). A card is
the 3 x 3 of inputs (a work's in its first row), an arrow, the output with its count, and over it the station it
needs (the workbench; the first furnace hot enough). Two tabs (Recipes, Uses) and `<` n/m `>` pages head it;
a click on any item of the list or the card shows its recipes, a right click its uses (creative's list keeps its
right click for one of the stack, its Uses through the tab); Back (at the foot of its lines) returns to the card before on its page (32
remembered). Hovering a card's item names it. Fill lays the card in view when it is a grid recipe. Scripts:
`view:<item>`, `uses:<item>`, `turn:1` / `turn:-1`, `viewback`, `fill`. `inventory::Shown`,
`recipes_of`, `uses_of`.
Alternatives rejected: JEI's R and U keys over any slot (a key while the inventory is open would need its own
binding; the right click does it); a popup window over the screen (the dock already has the room).
Amended by ADR 0278: the cards moved out of the dock into the recipe window.

### The recipe window in the middle, stations on its left [ADR 0278, 2026-11-28]
As JEI's recipe screen (the developer's call above). A click on an item of the item list or the favourites (on a
crafting screen; creative's click still lifts a stack), any item in the window, or **R** / **U** over any item
(list, favourites, slot, window) opens a window in the middle between the two docks, over the dimmed inventory, at
most 680 x 640: its header the item's icon and name, the **Recipes** and **Uses** tabs, **< Back** (32 remembered,
forgotten when it closes) and **x**; along its top a tab a **category**, its station's icon: the hand's 2 x 2 (a
grid glyph), the workbench (a grid recipe wider or taller than 2), and a fire for each furnace by the **coolest
furnace hot enough** for the work (a campfire's tin melt, the crucible's copper; a work no furnace reaches has a
"?" tab), in that order; down its left the chosen category's **catalysts**, the stations that do it (the workbench
for the hand's and the bench's; for a fire it and every hotter furnace). Under the tabs the category's name and
`<` k/n `>`; then its cards as **rows** (as many as fit, the wheel scrolls them, a thin scrollbar): the inputs in
the recipe's grid (a work's input, second metal and mould in a line), an arrow, the output with its count, the
station, a work's heat and seconds; on the inventory and workbench screens a **+** at the row's lower right fills
the grid with that row's recipe (`fill_plan`, the lacking cells red) and closes the window onto it, dim for a bench
recipe at the 2 x 2. An item on it: a click its recipes, a right click its uses; a station's (a catalyst, a tab
right clicked, the station on a row) **all its categories make**: a station's Uses are its own uses and every card
of the categories it is a catalyst of. Esc or a click beside it closes the window, not the inventory; Backspace is
Back. An item with no recipe says where it comes from, as 0240's card did.
The item list becomes JEI's ingredient list: the search at its foot, `<` k/n `>` in its title row (the title only
where it fits beside them), the wheel still scrolls it. **Favourites** (JEI's bookmarks) are docked at the left edge,
the list's mirror (as many columns as the list, as the room allows, at least one): **A** over any item adds it or
takes it out; a click there does what it does in the list; kept as item names, one a line, in `favourites.txt`
beside the settings file (`favs=` names another; unknown names skipped; read and written only where the settings
are). The inventory window stays centred between the two docks. To make room for a one-wide favourites column at
1280 x 720 beside the inventory (992 px wide), the list narrows to 4 columns when it must (the setting's own least;
0234's 5 was the floor).
Keys: the Keys page's group "Recipes (in the inventory)": `key.recipes` R, `key.uses` U, `key.favourite` A; they
act only with the inventory open, so sharing a key with a world action (A is Left) is no clash.
Scripts: `view:<item>` and `uses:<item>` open it, `cat:<k>` a tab, `turn:1` / `turn:-1` its pages, `wheel:<n>` the
wheel at the pointer, `viewback`, `fill` (the first row in view), `recipes`, `uses`, `favourite` (the keys over the
pointer), `esc`. `inventory::Shown`, `Cat`, `cat_of`, `catalysts`, `win_layout`, `row_boxes`.
Alternatives rejected: a work under the first furnace in the file as 0240's card had (the crucible stood for the
tin melt a campfire does); clicking an item in creative's list opening the window (it lifts a stack; R and U do it);
scrolling the favourites (shortcut: as many as fit are shown, the rest kept).
Replaces: 0240's card in the dock, its tabs, pages and Fill button, its station "the first furnace hot enough".

### The lift [0496, 2026-12-18]
The `lift` (block 884; `lift lit` 885 while powered; the draft `lift` model): a car floor at the foot of a shaft of free cells. The place
button on it, powered, holds the ape standing on its floor (a chair's seat, `ToClient::Seat` each tick; `phys::seat_eye` gives a lift
the standing eye, and the server's seated step keeps a lift's rider as a chair's) and carries it at 2 m/s to the next stop
up, else down: the next layer with a solid cell beside the shaft and two free over that (a floor to walk out on), else the shaft's end
under any cell that is not air (none open to the sky; 64 layers at most). The shaft and the rider's two cells must be air: a lift
stops under a torch, a plant, a ladder or water and never breaks or drops it (the review's call, simpler than dropping what it
meets). The platform block moves with it cell by cell; the rider's own client draws it under its feet (`Models::lifted`), so it
rises with it. It waits while another player's feet or head is in its next cell; a block put in its way mid-ride ends the ride
where it has come to. At the stop the ape stands on it. Unpowered it says so. Power: a `use` row, 3 kW, `lit = ["lift lit"]`, drawn only while it
rides; standing it draws a 10 W standby (`lifts::STANDBY_W`, its controls) that keeps it lit while its network gives power. The
cell it rides through draws, so a ride stays powered only with the network beside its shaft (a cable up it).
Alternatives rejected: the platform as a moving rigid body (bodies already carry who stands on them, but a body's cell is a full
solid cube and is drawn as one, not as the lift's model); a teleport with a fade (the seat moves the ape smoothly already).
Open: lit by the standby, it may still lack its 3 kW for a ride (it rides anyway: no brown-out yet); another's lift
seen stepping a cell at a time; the ride moves in the server's 20 Hz steps; a ride under way is not saved; a call from another floor.

### The gravity rail and the gravity train [0509, 2026-12-17]
The `gravity rail` (blocks 1000 to 1005: straight in two turns and a slope in four; the draft `gravity rail` and `gravity rail slope` models
of tools/paint_gravity.py; 6 steel ingots round a bronze one make 16): laid and turned as the rail is (ADR 0402), but it turns only to
gravity rails and has no bend. A cart on it feels the true pull along its way (`World::gravity` dotted with the rail's direction, real
radial gravity) and loses nothing (no slope constant, no rolling friction, no drag), up to 200 m/s. So a straight tunnel between two points
of the ground, a chord through the rock stepped to the grid's layers, is a gravity train: let go at one end, a cart falls and coasts up
to near the far end with no power, in the chord's half period, the same for any chord: pi sqrt(R / g), 44 s on the 4 km Terra and 63 s
on the 8 km one. Measured (`rail::tests::a_cart_falls_through_a_chord_to_the_far_end`, a 301 m chord 27 m deep through the 531 m test
planet): 15.6 s against 16.24 s for a bead on the straight chord in the same field (16.34 for a uniform ball), stopping 4 m short of the
far end (the stepped track's corners); plain rail in the same tunnel stops 101 m short. Age: Electric, a side branch beside the railway
(steel in bulk is step 3; the long tunnel wants its mining drill).
Alternatives rejected: real gravity on every rail (the developer's slope feel, `SLOPE`, would change for all of them, and rail's
friction would still stop the train); a frictionless rail with the slope constant (its time would not be the chord's).
Open: the gravity rail is lossless by decree (polished and greased, an honest vacuum tube would be the real thing); a cart at 30 m/s
passes through a player in its way as any cart does; a chord longer than a face's seam is not possible (rails end there).

### The hydrogen balloon [0510, 2026-12-17]
The `balloon` (block 1007; the draft `balloon` model: a wicker basket, its envelope netted on it, a fill valve and an instrument box;
5 rubber, 3 plant fibre and a sand): the place button on it with a hydrogen tank in hand (from the electrolyser) fills it, the tank
given back empty, and the ape stands in its basket (a seat, `rides`, as a cart's). It flies as a rigid body of its envelope cells and
basket (blocks 1008, 1009; a shell 9 m across) that the solver leaves alone (as ejecta in flight) and `crates/server/src/balloons.rs`
moves by `engine::balloon`: a zero-pressure envelope of 240 m3, 150 kg dry, 80 kg rider, 10 kg sand. Its lift is the air it puts aside:
the air's density from the world's isothermal column (`phases::pressure`, its datum's temperature) at the weather's temperature at that
height; the hydrogen swells until the envelope is full and the overflow leaves by the neck, so it climbs to where a full envelope weighs
what it carries and levels off: 609 m on a standard air (88 kPa, 1.08 kg/m3), reached at 625 m in the test, some 5 m/s up off
the ground; in the world's own colder air (its lapse, `bake::air::Params::cool`) higher: 964 m in a filmed run on the 4 km Terra (81 kPa, -11 C), then sinking at 1 m/s (before the air thinned from 800 m up, which lowers it somewhat). The envelope is sized for that: the air is deadly from about 1,100 m (needs.md), so the ceiling, its ballast let
go too, stays under it (a 500 m3 one levelled at 3.5 km and its rider choked at 1.5). What it let go past the ceiling is lift lost: it then
sinks slowly (1 m/s) until ballast is let go (forward key, 1 kg/s), as a real one does. Back vents hydrogen at the crown (0.4 kg/s); emptied, it comes down under its cloth at under 8 m/s. It is dragged by
the air (a sphere's drag) towards the weather's wind there. Its rider is told once how it flies, and when half the ballast
and all of it is gone (a line of its numbers every 5 s until 2026-12-26). Down, with nobody aboard, it packs into its block where its basket stands. From 1 km over the 4 km
Terra (radius 3.9 km) its horizon is 2.9 km off and bends round you. Age: Electric, after the electrolyser (step 4: hydrogen). Not for the Space age: it climbs no
higher than the air holds it.
Alternatives rejected: the column in a pull falling as the distance squared (truer over these small planets, but it holds
far more air high up than the body's air's mass is reckoned with, `Atmos::new`, and on the 4 km Terra it never thins enough: the
balloon would leave for space); a hot-air balloon (built since as an airship of blocks, "Airships built of blocks" below); a seat
moved with no body (nobody would see the balloon); the solver stepping it (it would have to learn buoyancy in air for one body).
Every cell of it, envelope and basket, meets the land: a move that would put one in a solid block is tried upright only, then level
only, else held (a roof over its crown holds it under; `a_balloon_under_a_roof_stays_under_it`). It drifts with the air grid's wind
at its layer (`weather::View::wind_at`, the four layers' tops 30, 150, 500 and 1,500 m; the surface's under the first). It is saved
with the world: its body's id, flight (gas, ballast, speed) and whether one rode it, after the works in the rigid bodies' tail,
flagged by bit 21 of `next` (`BALLOONS_BIT`; a save format change, no version bump, a save without it loads the body as cloth; the
rigid bodies' id counter is so capped at 2^21, asserted on saving). Loaded with a rider, it hangs still where it was, venting
nothing, however long, until a player stands at its basket (its rider, put back where the save had them), who is aboard again
(`a_balloon_in_flight_is_saved_and_its_rider_boards_again`); loaded without one, it comes down as an empty one. Its gas and ballast
are in the server's hash. A packed balloon with no room for its 9 x 9 x 12 m body over it is refused before the tank is taken.
With a block in hand the place button puts the block against a gravimeter or a packed balloon rather than using it.
Open: no gas leak, no superheat by the sun; a rider jumping out falls; any player at its basket boards a waiting balloon, not only
its rider. Known replay limit: the wind it drifts on is the weather's view, which a worker finishes on a tick the wall clock
decides, so a replay of a balloon flight can drift apart (the weather's hash is in the server's, so it is seen when it does).

### The star telescope [0507, 2026-12-17]
The `star telescope` (block 1100, its model by `tools/paint_sky.py`): a bronze refractor on a wooden tripod, the Steam Age's (glass and
bronze are the Steam Age's own, and the sky is there from the first night): glass, three bronze ingots and two sticks at the workbench.
Its row's `window = "telescope"` (one of `blocks::WINDOWS`) is no window: the place button puts the view through it, the
client's alone (the server is not told), with the handheld telescope's narrow zoom held without a button, 16x at first, the wheel 2x
to 64x, the mouse aiming at the zoomed speed, the feet held still; the place button again, Esc, or a step 3 m away leaves it. A clock
drive turns the look with the sky (`telescope::drive`: the look kept on one direction of the inertial frame as the body turns), since
a day of 30 minutes takes Luna across an 8x view in seconds. Its readouts stand in a band at the foot of the view, clear of Luna's
disc at any zoom (at 64x she fills half the view's height). Through it she is drawn as she looks: the night's moon gain (4.5,
so a small moon is found in the dark) fades to the day's 1.6 as the view narrows (from the projection, `moon_gain`), so her regolith
reads grey with mare and highland apart; her chunks split by her size on screen (`View::lod_dist`: the distance over the zoom, for
another body than the camera's), so at 64x her craters show with light and shade; the telescope's own model is not drawn. Through it is the sky the
renderer draws, nothing drawn for it: Luna's phases and her face, the sun's eclipses, the stars. The dig button held half a second on
Luna names her rock province under the reticle and the minerals that form in it on her (`engine::telescope`: the line of sight met
with her sphere where `World::place` puts her, her map's cell there, `data/minerals.toml`'s kinds of that province and body), so her
ground is mapped from home before the rocket. A meteorite on its way (`App::meteors`) is boxed where it is, and "will land near
<way> in <s>" from where the player stands (`meteorites::way`). Luna's map is asked for on the worker when she is not loaded.
Alternatives rejected: a second camera inside the telescope (the handheld one's zoom is the same view, no renderer change); the
province named at once (a held half second reads as taking a sighting, and stops a sweep of the mouse naming every province it
crosses).
Open: the view is the ape's eye, not the eyepiece's; the reticle is all there is of the eyepiece (no round mask); Luna's ground is
named by her sphere, not her relief (a few km of relief on her moves a province's edge by a pixel at 64x); a sighting is not kept
(on the map, a journal page); near particles (leaves, rain) are drawn magnified across the view; on a small test planet
her 1 m blocks are a pixel at 64x and her limb shows their terraces.
### The lift's power at its foot, its call and its load; a bucket's picture by its fluid; a work's every output [0500, 2026-12-17]
- A ride draws the lift's 3 kW from the network at its **base**, the shaft's foot (the lowest air cell under the car, or the car
  there): `power()` adds it to the network a machine or cable beside the base is in and gives the ride that network's share. No
  machine beside the base: no ride ("no power at its shaft's foot"). A share under one (a brown-out) holds the car where it is
  until power comes back. The car itself draws only its standby, for its light. The base is the foot rather than the cell the lift
  was placed in so there is nothing to keep or save.
- **A call:** the place button on the car or on a cell of its shaft (`phys::lift_car`: the first cell not air over or under an air
  cell, if a car) rides it when the player stands on it, else calls it, empty, to the stop at the player's floor (the shaft cell
  under its feet or at them, beside a floor or at an end). The client aims into a shaft only with nothing that places in hand. A
  player stepping on an empty car under way and using it takes it on.
- **A load:** a ride is not saved; each saved car not at a stop sets off, empty, to its next stop as the save loads (the smaller
  change: no save format change). Its rider loads standing on it.
- **A full bucket's slot picture** is tinted by its fluid: the pixels of the model's part named `water` times the fluid's
  `colour` over water's (data/fluids.toml), so water is unchanged; every bucket's picture, a steel one's full model too, looks
  down into its mouth. The model in hand and in a pile is not tinted: a model's pieces carry no colour of their own to the GPU
  (`Piece` holds a transform and flag words), so a tint there means a new per-piece colour and a shader change, not this round.
- **`/give <bucket> of <fluid> [n]`** gives that bucket holding a block of the fluid at its pour heat: a check's way to a lava
  or an oil bucket.
- **A car's light** is its base's network: lit while the network its ride draws on gives power, whatever its own cell touches.
- **A lift ends** when its car is dug; an empty car that has waited 30 s (a brown-out, no network at its base, a player in its
  way) gives up and stands where it is. A ride never draws on the car's own network, and a riding car is listed once on a
  screen, by its ride. An empty car going on after a load takes a player whose feet are in it (one saved riding it) as its rider.
- **Every rider's car** is drawn under its feet at their height over its floor, another player's (its figure eased between
  rosters) as this client's own, so no one sees a car step a cell at a time.
- **The recipe viewer** shows a work's third input and up to three outputs; it is found from any of its outputs and its third
  input. Only a row of several outputs makes room for them (its text wraps).
Replaces: 0496's "the cell it rides through draws", its brown-out and its open "a ride under way is not saved; a call from another floor".
Open: a bucket in hand or in a pile shows water's colour whatever it holds.

## Block patterns with parts [0039]

- A block's look can be a shader pattern drawn by `texel` in `crates/client/src/shader.wgsl`: plain, grass, stone and
  eight more: pebbles, speckle, frame, weave, planks, tiles, bricks, rings (ids 3-10 in `Look.info`'s low byte). The page
  `tools/review/workbench.html` (`PATTERNS`, `darker`, `lighter`, `part`, `texel`) is the place to design them; a new
  pattern goes into `part` in both with `game: true`.
- Optional block fields (`crates/engine/src/blocks.rs`, `deny_unknown_fields` kept): `colour2`, `colour3` (0..1; default
  the page's `darker` x 0.55 and `lighter` x 1.25 + 0.2 capped at 1 of `colour`, rounded to two places), `size` (1..8
  texels, whole) and `amount` (0..1) (defaults per pattern; plain, grass and stone refuse them), `contrast` (0..2,
  default 1, exactly the old look at 1), `side` (a non-grass block takes the named block's whole look on its four sides
  and foot; grass keeps its fringe rule).
- The `looks` buffer is 64 bytes a block (`Look`: colour, info; colour2, size; colour3, amount; contrast). On a side the
  pattern's x runs along the face and y down from its top edge. WGSL rounds halves to even, so the page's `Math.round`
  is `floor(v + 0.5)`. The registry hash covers the file's whole text.
- A painted texture wins over a pattern: patterns are the fallback for a block or face with no PNG [0039, amended 0045,
  0084; also studio-and-art.md]. The CPU draws the hotbar cubes and the bounce rays with the block's base colour (the
  painting's mean when painted).

### Coal yields lumps; the coal torch [0317, 2026-11-30]
The developer's call (bugs/2026-11-30_20-32-19): a survival dig of coal gives two coal lumps and leaves the cell open,
by hand or by pick, not coal rubble. A block row may name `yields = [item, n]` (1..64): a dig gives those in place of
the block or its rubble; its rubble twin stays (worlds holding coal rubble load) and gives them too. A row that yields
names no bedding, joints or span (a loosened neighbour would take the dug block's rubble). The coal lump is the fuel it
was (80 s at 1300 C, a log 40 s at 1150 C). The coal torch (block 123): a coal lump over a stick, four by hand, a torch
in every way with light [0.80, 0.47, 0.18], above the torch's, under the lamp's.
Loose ore (copper, tin and gold gravel, bog iron, bauxite, gossan) stacks by 64 as gravel and soil do; rock, rubble
and hard ore keep 16 (bugs/2026-11-30_20-03-54).

### An ingot is nine nuggets [0326, 2026-12-01]
The developer's call: a copper ingot is nine copper nuggets, both ways at the grid (nine fill the workbench's 3 x 3
into one ingot; one ingot splits into nine by hand), and the crucible melts nine nuggets into an ingot (was four).
A copper gravel melts into one nugget at 1085 C in 2 s (was two gravel an ingot in 8 s), so gravel is the slow
road to copper and malachite or chalcopyrite rubble (one an ingot) the fast one. The nugget weighs a ninth of the
ingot, derived from the grid that splits one: a grid recipe's output may now name its own mass when grids make each
other (the ingot keeps its 1 kg), and the check that every grid recipe weighs what it takes still holds; a cast's
output and a full bucket name none, as before. Only copper has nuggets; tin, bronze and iron wait for the developer.

### The hand axe is gone; every tool is of one kind [0331, 2026-12-01]
The developer's call: a tool digs faster only the blocks that name its kind, with no exception. The hand axe (0288:
flint over a loose stone, `tool = "any"`, every kind at grade 1) sped up every block and looked like the other flint
tools, so it read as "a shovel digs logs fast"; it is deleted with its recipe, model, journal entry and the `"any"`
kind (a tool row names one of `blocks::TOOLS`, `fire` or `hoe`). The first tools are the hafted flint ones at the
workbench (two flint over two logs by hand), the knife by hand; logs and the bench's flint come by bare hands.
Prospecting starts with the flint pick (16 m). A save holding a hand axe loads it as an empty slot
(`items::DELETED`). Tests that used it hold a flint pick (rock) or a flint axe (lying in a pile) instead.

### A dropped stack floats on a denser liquid [0336, 2026-12-01]
Every item weighs a density (`recipes::density_of`, kg/m3): a block item its cell's (by its sound, wood 600), an item
its row's `density` in `data/items.toml` or else its `look` block's; the ingots have their metals' (iron 7,874, copper
8,960), charcoal 400, plant fibre 500, tinder 300. A stack laid in the world (`Server::lay`: a drop, a throw, a death,
a dig's yield) sinks through liquids lighter than it and lies in the cell over the first denser one, and one let go
under a denser liquid comes up to its top: a log lies on a pool's surface, iron on its floor, every fluid by its row's
density. The developer's call (2026-12-01), with gases rising and sinking by their weight and heat, which the near
gas already did (its cell's density is its mass, smoke's included; ADR 0191), now held by a test that hot CO2 climbs
out of a pit where cool CO2 pools.
A floating stack lies in the liquid's top cell and the client draws it at the surface (half a cell deep, half a cell
up). Once a second every pile not where its stacks rest is laid again (`Server::float_piles`): a log on a dry floor
floats up when water comes in and comes down when it drains or is scooped away; a pile whose stacks all float drifts a
cell toward the lowest surface beside it (at least 1 cm lower, its water looked for down to 4 open cells), so a
river carries it at a cell a second. The developer asked for these limits gone (2026-12-01).
Shortcuts: the current is the slope of the surfaces, not the water's own speed (the store keeps none), so nothing
drifts on a level sea or lake, and wind does not push; a block's density is still one a sound (a metal ore no heavier
than its rock; ice 917, so it floats).
Review (2026-12-01): a stack let go under a flooded ceiling rests against it (a test), and one sinking through a
lighter liquid stops on a denser one under it (water on lava).

### A dropped stack is a loose body with a box of its own [0341, 2026-12-01]
Every stack let go in the world (a dig's yield, a throw, a put-down, a death, a chest or furnace broken, a torch
knocked off) is its own loose rigid body (`engine::rigid::Loose`, ADR 0226's bodies): a box by its kind (a block
item a 26 cm cube, a tool 55 x 16 x 6.5 cm, any other item 32 x 32 x 8 cm: 30 % bigger than first built, the
developer's call on 2026-12-01), as heavy as that box of what it is made of
(0336's densities). They fall, tumble, rest on each other and sleep, so a death's 36 stacks heap where it fell
(about half a metre high and wide) instead of a tower of piles; under `World::gravity` like everything, so one let go
in orbit keeps an orbit of its own. A throw lets go from the hand at 5 m/s ahead and 2 m/s up over the thrower's own
motion; a death at its middle with its motion; each stack spread 0.3 m and given a small push and spin of its own
by the tick (the same on every run). A player takes a stack by walking within reach of it (1.5 m of its feet); what
it put down waits until it steps away. In a liquid a loose stack is held up by what it puts aside, slowed (2 /s
of its speed a second, 8 when all under, so a log stops bobbing within a second) and pushed down the surface's
slope: a log floats, iron sinks, a river carries a log. The developer's call (2026-12-01): "they really have hitboxes
so they can lay chaotically on each other in a pile; in space they orbit, plus the momentum of the throw".
Only the last death is marked: its stacks carry the player's mark and the mark's cells follow them once a second.
On the wire `ToClient::Rigid` carries them in `loose`; in a save they follow the bodies (the top bit of the saved id
counter says so, so older saves read as they were), with which bodies slept in a liquid and the contacts' warm starts,
so a loaded server goes on as the running one does. An old save's piles become loose stacks where they lay.
Shortcuts: one box a kind, not the model's bounds, and a stack weighs its box whatever its count; only loose stacks
feel liquids (bodies of blocks and lava bombs pass through as before); the current is still the surface's slope;
stacks are not merged, so a dug field is many bodies (each asleep within seconds). Replaces 0336's float and drift of
piles. Opening a pile by its cell in the inventory has nothing to open now (old piles only).
Review (2026-12-01): a loose stack at a body whose ground is not in yet (an old save's pile on Luna, one in flight)
fell through it: held where it is, its motion kept, until the ground comes in, and not woken by liquids there; loose
stacks were solid to a walk, so a full pack could not cross a death heap: they are walked through now (a test holds
both); a cooled loose scoria was counted as a flying bomb. Kept: a corrupt save tail drops every one-cell body, since
the loose cannot be told from the rest without it; the count of loose bodies has no cap or despawn (perf-debt row).

### A crowd of dropped stacks is poured, not solved [0474, 2026-12-16]
Stacks let go at one spot lie in each other, and the solver's contacts grow with the square of their number: 100 were
2.7 million contacts and 3.7 s a tick, 500 were 15 million and 28 s (test build, shared PC), every bit of it in the
solver. So past a crowd size a loose stack (0341) is **poured**: it falls by itself, as a point, through thirds of a
cell a side. A third that holds four stacks at rest is ground to it; it slides down the heap's side while there is a
lower third beside it and sleeps, lying flat, where there is none. One let go inside the heap goes up to its top. What
comes of it is a heap about as large as its stacks (1,500 of them some 6 m to its edge on a slope).
**The rule: stacks that lie in each other are never solved against each other**, wherever they come from. Poured are:
- a crowd: **over 48** loose stacks in the 3 m cube round one, and those within 2 m more of such a place;
- an island (0449) of any size whose stacks touch at over 400 points (1,700 until 2026-12-26), or with more pairs deep in each other than it
  has stacks (some 18 let go at one point, a thinned heap woken). One once poured stays poured, lying or not, until it
  is taken; the save keeps that among the contacts' deep pairs, as the stack paired with itself.
A poured stack touches nothing: a block or a boulder that falls on a crowd's heap goes through it to the ground, and
what it comes over goes up to its top and down its sides. A dozen mixed stacks let go together are
under both and tumble; a death's full pack is poured since 2026-12-26: solved it was 39 ms a tick for a second (test build), and the
world ran slow for everyone each time somebody died.
Worked out from where the stacks are, so a loaded world goes on alike, and every run is
the same. No stack is merged or lost, and no count changes.
A crowd's sleeper whose third below no longer holds it wakes and falls, whatever took what it lay on (a player, a
belt, a command, a dig, a ship that left), and one in rock (rubble gone back into the grid, a block placed) goes up to
the first free place over it. What lies on a build under way goes with it: a poured stack over the build's blocks, or
on a lower one that is, is moved and turned by what the build moved and turned in the step, asleep or not. It still feels gravity, a liquid, a gas body's cloud tops, a belt and a
build's blocks under it; the death's mark works as for any other.
Rejected: merging like stacks (a mixed heap has none), a cap on contacts or pairs (the stacks in each other never
part), sleeping a crowd where it is (it hangs in the air, and wakes into the same cost), the old piles (a load turns
them into loose stacks again).
Shortcuts: a poured stack strikes nothing on its way, and lies a little into its neighbours and into a wall beside it.
On a deck under way a heap's thirds are the planet's, not the deck's: what lies is carried exactly, what is let go on
it meanwhile heaps a little unevenly. A poured stack left alone falls flat, it does not tumble. A pile that never was
poured is the solver's; one asleep wakes too when what it touches from above moves off, is taken or loses a block.

### Dev tools: the dev laser and the dev heat gun [0361, 2026-12-02]
Two items, `dev laser` and `dev heat gun` (data/items.toml, models by tools/paint_clutter.py), with no recipe: `/give`
or creative's items tab hands them out, and only an operator fires one (`Server::admin`: everyone on singleplayer's
server), no spectator; anyone else's beam is let go. A beam that cannot fire a tick (its player dead, its body's
ground not in) is kept, not let go, and the client sends it again each second while held, so a lost one comes back. The developer's request (2026-12-02): both with a
power the wheel sets, at the most "rapidly heat up rocks and oceans and destroy chunks off land". Held, either mouse
button sends `ToServer::Beam(Some((dir, power)))` on a change, at most a tick apart, `None` let go; the wheel steps
the tool's power by 1.25x within `net::DEV_POWER` (1 to 10,000), the server clamps it (a NaN is 1). Every tick the
server walks the beam from the eye along `dir`, 160 m in 0.25 m steps. The laser owes `power` blocks a second and
takes the whole ones, the solid cells nearest the cell it meets within a ball of twice as many cells: a tunnel at
high power; no drops. The heat gun puts `power` x 10 MW into what it meets, by the game's own rules: water (it stops
at water, passes lava) boiled nearest first at `impact::boil`'s heat a unit, booked in the water's `vapour` and let
into the near gas as steam; rock warmed until it has taken `impact::melt`'s heat for a cubic metre, then poured as
lava where it stood (`pour_melt`); ice and snow at water ice's latent heat into their water (a block of ice its
`U` units, snow 0.3 of that, booked out of `froze` as a thaw is); a block that burns set alight at 300 C; with nothing in reach the near gas 3 m
ahead warmed (`Gas::heat`), to 1500 K at most. All beams together make at most 500 edits a tick (10,000 a second),
joined to the tick's edits as a dig's are (regapped, falls woken); never a closed floor nor a gas body's cell, which
the world refuses. The heat kept by cell is forgotten when a body is added.
Shortcuts: the ball stays on the hit cell's face; water boils whole units without warming first.

Amended [2026-12-02] (three limits lifted):
- **Each material melts at its own heat** (`fluids::melt_of`, data only): a block whose row names `melts = [fluid,
  share]` becomes that share of a block of it (snow: water, 0.125, the snow store's 125 kg/m3; fresh snow is 50-300);
  else the fluid whose `freeze` makes the block (or its rubble's) a block of it (ice water, a metal its molten metal,
  0363 (molten metals, `sky-weather-and-water.md`); basalt lava); else lava (rock, ore). The heat is the fluid's
  row's, real and unscaled as the crater's rock (`impact::melt`): density x (capacity x (pour - 15 C) + latent), a
  block's share of it (rock 4.6 GJ/m3, copper 5.7, iron 10.9, tin 0.88, ice 334 MJ, snow 42). A metal or ice poured is
  booked out of `froze` as a thaw is, lava as erupted, snow's water as made (a block the snow store packed pours
  nothing: the tick's edits give its units back). A cell already past its melt takes none of the beam's heat.
- **Other players see the beam**: `ToClient::Beams(Vec<net::Beam>)` (who, eye, unit way, tool 0 laser 1 heat gun,
  power), the last variant, to each client for the beams firing within 160 m + `SEE` of it but its own, when the
  list changes (a tenth of a metre, a thousandth of a radian, a power) and once a second while any fire, empty once
  when the last stops; `fits` refuses more than 64, a way that is no unit, a tool past 1, a power outside
  `DEV_POWER`. The client draws each as its own (`draw_beam`), forgets a list two seconds unrefreshed.
- **Heated rock cools and spreads** (`Server::dev_conduct_part`: each tick a twentieth of the cells, by a hash of
  the cell, steps a second's worth, so every cell and pair once a second): each held cell conducts through each face
  into the solid cell beside it (rock 2.0 W/(m K), Turcotte and Schubert), gives heat at each open face by
  `liquid::surface` (radiation at emissivity 0.9 and free convection, through half a block of itself), on the
  world's heat (HEAT_PACE x LIGHT: 300 times real, as lava cools); forgotten within 0.5 K of rest, and a cell within
  5 K warms no new cell (its heat into rock at rest is the rest's). A cell conduction warms to its block's melt melts
  as the beam melts it. New cells are held only under nine tenths of the cap; a heat-gun cell at the cap forgets the
  coldest tenth (by heat, then cell), never all. No ground-temperature grid of cells existed to
  reuse (the seasons' ground heat is a column's, lava's rock a semi-infinite solid's); lava already freezes back
  into basalt (0193). Filmed rock heat has no look: the heat map is not drawn.
Shortcuts left: the heat map is not saved (a load forgets it); the air at an open face is 15 C and a fluid there is
air; every block conducts and stores heat as rock; heat conducted in lights nothing; a cell over a face's edge is not
reached; an ore melts into lava only (its 1 to 3 ingots are well under a unit of molten metal).
Amended again [2026-12-02] (four more limits lifted):
- **The heat map is saved**: save version 25 keeps `dev_heat` after `gen`, the held cells sorted with their joules
  and the fluid the melts still owe by kind (below); a 24 lies on disk as `Save<_, _, ()>` and loads with none. A
  loaded map is kept under the world as loaded (its bodies' count).
- **Each material holds and passes heat as it does**: `data/thermal.toml` (`engine::thermal`) gives classes of a
  conductivity, W/(m K), and a capacity, J/(m3 K), with the blocks of each; the first class (rock: 2.0, 2.4e6,
  Turcotte and Schubert table 4.1, basalt 2900 kg/m3 x 840 J/(kg K)) is every block no class names, and the class
  marked `rubble` (gravel: 0.6, 1.4e6) every rubble block. Soil, wet soil, sand, snow and ice are Oke's Boundary
  Layer Climates table 2.1; lunar regolith 0.01 (Langseth 1976), martian soil 0.039 (InSight HP3); wood 0.14, 1.0e6
  (Wood Handbook); plants an estimate (0.05, 0.18e6: a crown is mostly air); coal, glass, diamond and the metals
  (copper 401, 3.45e6; tin 66.8; iron 80.4; bronze 50; iron-nickel 30) the CRC Handbook's. A test checks every block
  resolves. The map stores joules; a cell's temperature is its heat over its capacity, held at its melt's pour heat
  while it takes its latent heat (snow and ice, melting at 0 C under the rest's 15 C, show the rest and pass nothing
  on while they melt). Two cells pass heat through their half-cells in series, 2 k_a k_b / (k_a + k_b), held to a
  sixth of what levels the two in a step so an explicit step never overshoots (only diamond meets that hold). What
  burns lights at 300 C over its own capacity.
- **An ore melts into its metal and lava**: a block that melts into lava and that a furnace melt (or its rubble's)
  turns into an ingot or nugget (data/recipes.toml) gives that metal's mass a block (an ingot 1 kg, a nugget a ninth:
  malachite, chalcopyrite, cassiterite, bog iron and hematite 1 kg, tin gravel 0.5, copper gravel 0.11) as its
  `molten <metal>` by that fluid's density (1 kg of copper is 0.51 of a unit), and lava for the rest of the block's
  2600 kg; the mass melted is the mass poured. What falls short of a whole unit is owed by fluid kind
  (`Server::dev_owed`, saved) and poured with the next melt's, never rounded away; metal is booked out of `froze`
  as a thaw is, lava as erupted.
- **Heat and the beam's ball cross a face's edge**: a cell's four neighbours on its layer and the ball's cells are
  walked with `world::fold`, as water flows, onto the next face (each cell once).
Cost: 32,768 held cells median 2.2 ms a tick, `play` profile, as before within the noise (`docs/perf-debt.md`).
Shortcuts left: the air at an open face is 15 C and a fluid there is air; every face radiates at rock's emissivity;
heat conducted in lights nothing; a block row added by a live reload is rock's until the next start; an ore's metal
is the furnace's yield (1 kg a block), not its mineral's real share.

## Electricity and Luna's own resources

### Lit rims, solar power and Luna's thorium, rare earths and helium-3 [0365, 2026-12-02]
Research features 7 and 8 (`docs/research/luna-features.md`).
- **Lit rims.** Luna's `ice` stage also marches the sun round each polar 8 m cell (within 20 degrees of a pole): its
  centre at 32 hours of a day on 8 days of her year, the declination swinging `sky::INCLINATION` either way, seen
  from 1 m over the ground, below the flat horizon too where the ground falls away round a height (`polar_sunlit`).
  A cell lit `luna::LIT` (0.8) of the year or more is the kind `lit rim` (`LIT_RIM` 51, the last of `luna::MORE`), laid
  over any kind but a metal crater or the polar shadow: regolith with half its top in patches of fresh regolith (taste
  default). Her map is version 104; a world made on 103 (every Luna before this) keeps it, without the rims
  (`luna::BEFORE_RIMS`, found by the hash its save names, as 102 is). `report=1`'s `luna` gains
  `lit_rims`: how many, their area, and the nearest to the polar ice with a stand line on it.
- **The smallest true network** (no power, energy or machine network existed: furnaces burn fuel, ADR 0141, and no
  shafts or cogs are built yet). `data/power.toml` (`engine::power`): a machine is a block and a kind, `panel`
  (area, efficiency, `tracks`), `store` (capacity J, rate W), `use` (watts, the `lit` block while fully powered) or
  `wire`. Machines that touch face to face are one network; each second of world time the server sums its panels'
  power (`power::sunlight`: the solar constant 1361 W/m2 by the inverse square of the body's distance from the sun,
  times area x efficiency x the cosine of the sun from the panel's up, 1 for a tracker, 0 when an opaque block within
  48 m or the ground out to 2 km is in the way), serves its uses first, charges its stores with the rest and spills
  what no store takes; short, the stores give back what they can at their rate. made + drawn = used + charged +
  spilled (`Server::power_ledger`). A lamp is lit only at its full power (the server swaps `electric lamp` and
  `electric lamp lit`). The charge API for a suit later: `power::draw` and `Server::draw_power(at, joules)`.
  The networks are kept between edits (built again after one that adds or takes a machine, a load, or a body
  coming in); each panel looks at the sun once a second, a twentieth of them a tick (`docs/perf-debt.md`).
- **An interim network** (principle 5): `docs/design/networks.md` says how; this one is self-contained and is
  replaced by the shared graph when wires are built. **New format:** `data/power.toml` (schema and checks in
  `engine::power`).
- **Taste default the developer may change:** electricity on Luna before the generator (progression.md's
  Industrial age), through solar, because the developer chose Luna's top 5.
- **Rows** (blocks 340 to 345): `solar panel` (1 m2 at 20 %, taste default: today's silicon), `solar tracker` (the
  panel on a rare-earth magnet motor), `electric flywheel` (9 MJ at 10 kW: an iron rotor of 1850 kg at a third of iron's
  0.6 x 200 MPa / 7870 kg/m3), `electric lamp` (60 W), `copper cable`. On Luna's equator one panel and a flywheel
  keep a lamp lit through her 14,400 s night; on a lit rim a tracker gives nearly constant power.
- **Luna's own resources** (in the bloomery): merrillite rubble with charcoal at 1400 C gives 8 rare earth oxide
  (8 kg of the 2600 kg block, 0.3 %; the thermal phosphorus process); a water bucket with 10 of the oxide at 100 C
  gives 1 thorium oxide (0.1 kg, a hundredth: thorium precipitates first), "feeds the Reactor later"; the oxide with
  two iron ingots at 1100 C sinters a rare earth magnet (2.8 kg), which under a solar panel makes the tracker.
  Helium-3 (taste default: placed now, for fusion later): mare regolith at 700 C gives 16 mg (10 ppb of 1600 kg,
  real, unscaled). Ilmenite is left alone: agent A's oxygen chain owns its reduction and titanium.
Shortcuts: the stores' charge is not saved (machines are found again among the edits, as crops); no wire losses,
overloads or networks across a face seam; glass cannot be made yet, so the panel and lamp wait for it (creative,
`/give`); hot water stands for the acid, and the slag, the rare earths left after thorium and the baked dust are
not given back; a rim across a face seam counts twice in the report; a machine on a body that never loads (a piece
of a broken body that is not in) waits outside every network.
Open: the motor the brief names beside the tracker (no motor exists yet); the suit's battery (agent A).

### Luna's water, air and suit [0366, 2026-12-02]
The research's features 1 to 3 (`docs/research/luna-features.md`). **Ice**: the polar shadow's band digs as `ice`
(no new block). On a body without air the band's generated ice is ice to the water's phases (`Solid::ice`), and a
followed ice block's open top takes the sun (`Ground::sun`: S times the sun's height, none under the horizon, under
any solid cell over it or in the bake's polar shadow) at `phases::ICE_ALBEDO` 0.5 (dusty cold-trap ice), paying the
latent heat of sublimation on the one ledger (0183): a block in her equatorial sun goes in 41,600 s by the shrinking
cube's law, in shade at -200 C it keeps. Carried ice sublimates the same way, one face of a block in the sun
(`phases::carried_sublimation`, the server per player each `AIR_EVERY`), each block gone booked out of the items.
**Oxygen**: gases are in tanks (`empty tank`, eight iron ingots, 8 kg; stack 1), each holding what a block of ice gives,
50 kmol of water, or what it splits into (50 kmol H2, 25 kmol O2). Furnace works (0141): ice + empty tank -> water
tank (any fire); in the new `electrolyser` furnace alone (`machine`): water tank + empty tank -> oxygen tank, the water's
tank left holding the hydrogen (`leaves` is a container's own empty one, or a pair of `recipes::TANK_LEAVES`; a
machine runs only the works that name it, never a fire's), and 2 regolith + empty tank -> 2 silicon + an
oxygen tank at 1400 C (molten regolith electrolysis); in a furnace at 1000 C (the bloomery): hydrogen tank + 8 ilmenite
rubble -> 8 reduced ilmenite (iron and rutile) + the tank holding the water, which splits again (its hydrogen back).
A hydrogen and an oxygen tank make `rocket propellant`, a plain item until a rocket; a grid takes no stack partly
used (a tank drawn from: `recipes::make`). `[chem]` in recipes.toml says
what each holds (kmol, `recipes::elements`); tests hold every work to its elements and every tank's `mass` to its
contents at IUPAC weights. Each work's `energy` (J) is real: Robie and Hemingway 1995's and NIST's formation
enthalpies, 52.5 kWh/kg H2 for electrolysis (IEA 2021): 24 MJ/kg O2 from ice, 36 from molten dust.
**Suit**: `space suit` (chest; `suit = { air_s, air_kg, battery_j, heater, warm }`), its payload the shares of air and
charge used. Where the head cannot breathe or the air harms, it breathes from the tank, and only while the tank has
air does the air outside harm nothing (an empty suit is no gas mask); its heater draws `heater` W/K under `warm`
(`vitals::suit_power_draw`) and while charged the core feels at least `warm`. Its `cooler` holds the body under 28 C
in the same way (ADR 0709, 2026-12-26: Luna's noon killed a player in it within five minutes, and no text said so): 2.4 W/K, some 20 minutes of that noon.
An oxygen tank in hand, the place button, fills it while the suit lacks air (`items::refill`, the tank's grams drawn; dry, its empty tank).
The charging bench fills it (`items::charge`, 2026-12-24). No suit: the 30-second breath rule stays. HUD: O2 and BAT
bars right of the core's sign, from the worn stack's payload (no wire change).
Taste defaults, the developer may change: sublimation at the real energy balance; a tank 20 minutes (`air_s` 1200);
a battery one Luna hour of her night (1200 s at -180 C felt: 240 kJ at 1 W/K to 20 C); the suit's warmth 10 C.
Shortcuts: the electrolyser's energy is only booked, not drawn: it burns fuel until it is wired to Luna's solar power
(a later step); its works are listed in the recipe viewer under the fire of their heat;
regolith counted as its silica alone; a pit's walls cast no shade on ice; a stack carried shows one face to the sun;
volatiles (CO, NH3, CH4) not added (nothing uses them yet); a sealed room's own air does not reach ice (0254's store
is not stepped), so ice melts to water only where a body's air is over 0 C or in a furnace.
*Amended 2026-12-03:* furnaces that burn fuel need oxygen as fire does (0311): one does not light under `fire::MIN_O2`
and chokes when the air round it falls under it, and while it burns near a player it breathes its oxygen out of the
near gas at its own heat release (`hrr` on its row: the campfire 20 kW (40 kW since 0471), the bloomery 75 kW). One with no open cell
beside it (packed among others, in a wall) draws the air at rest of its place, its chimney and draught. The electrolyser is exempt by a data flag on its furnace row (`electric = true` in recipes.toml, not a
name check): it is electric in reality, its fuel only a stand-in for the electrical energy booked, so it runs on Luna
until it is wired.

### A factory on every world, brought together for fusion (ADR 0700, 2026-12-24)
The developer's calls: factories on some of the worlds, their end products brought together on the huge ship (or a world of choice) for fusion; one fusion engine about five
times the 840 raw things it was (over twice since 2026-12-25: the entry "A shorter way from the elevator to fusion"); the fusion power plant waits for Jupiter's moons too, Lunar Armour stays early; Venus is a shortcut nobody needs; a puzzle and a reward
for each of the six main worlds (Terra, Luna, Mars, Mercury, Callisto, Ganymede), the rest to see; no shattered planet. What follows is Claude's, all numbers to be played.
- **The engine core**: 4 drive cores (64 fusion casings, 64 samarium-cobalt magnets, 64 superconducting tape each), a nozzle and 8 injectors with iridium tips (twice as many of
  each until 2026-12-25): 1,911 raw things of Luna, Mercury and Callisto. The **fusion cell** is 32 helium-3 and 32 deuterium and nothing else, so nothing burns before Ganymede.
- **Machines aboard huge ships** (`crates/server/src/works.rs`): the hull is one network; a machine goes on with the work it was last given, out of the ship's chests and into them.
  A cargo catcher aboard takes throws from the world it is over. Small ships run none.
- **Mars, the methane rocket**: `engine::orbit::POD_METHANE`, 16 stacks against 9: with the rocket and the pod the 18 slots of a gantry and a pad, so it needs a clear pad. Its
  empty hull travels as the last of the flight's cargo: no save or wire format changed. Down with no pad it is lost, as any rocket.
- **Mercury, the magnet motor** (block 3350): a wired machine with one on a face works 1.5 times as fast for 1.5 times the power, mining drills and diggers too, aboard as on the ground.
  More than one do no more. Not machines on a shaft, a fire or the sun, nor what has no work to hurry (pumps, stations, a mass driver).
- **Callisto, the iridium mining drill** (block 3351 to 3354): twice as fast for twice the power. The quarry and the borers take a magnet motor instead.
- **Ganymede, heavy ice melts** (`Server::melt_ice`): a piece off every stack each 10 s where it is over 0 C. A fridge with power or liquid nitrogen keeps it; the hold of a ship is
  warm, so deuterium is what flies. On belts, loose, in a machine and in a pod it keeps (shortcuts).
Alternatives rejected: rewards as upgrades in a menu (a thing you make and place says itself what it does); one rocket for all with a methane tank in it (the slots would not hold the load).
Block ids 3350 to 3369 are set aside for this. Open: every number, once played.

### Jupiter's moons: iridium, deuterium, europium, sulfur and power from her field (ADR 0648, 2026-12-23)
Claude's choices of the night, all taste defaults; block ids 3600 to 3699. No new multiblock (the developer, 2026-12-23).
- **Callisto**: `shocked iron`, 8 to 26 m under the ringed basins' pale floors; acid leaves 1 iridium of 4 rubble.
- **Ganymede**: `heavy ice` in pockets under the dark ground; the `isotope column` (40 kW, takes iridium to build) gives 8 deuterium a block, and
  32 with 32 helium-3 fill a fusion cell (since 2026-12-24 the only way).
- **Europa**: the `ice borer` (30 kW, a digger that takes ice alone, 3 by 3 and 64 down) opens the sea; `vent sulfide` in the rock of its floor and walls gives europium.
- The `belt suit` (space suit, lead, plastic, 2 europium): `shield` 40 g/cm2, 93 % of the belts, air for 30 minutes.
- **Io**: sulfur from the ground, acid with no galena; the `flux mast` (iridium and superconducting tape), a dynamo of the giant's field by the cube of the
  distance: 60 kW on Io, 19 on Europa, 6 on Ganymede, 2 on Callisto, and by their own fields some 14 on Puck and 4 to 7 on the inner moons of Saturn, Uranus and Neptune; nothing with no giant near. Open sky, no fuel, no night.
Open: every number, once played; whether deuterium should have uses besides the fusion cell.

### Mercury's industry: sunlight as a furnace, and the magnet robots move by [0570, 2026-12-22]
The developer's calls: Mercury as a world to land on, and robots made with what is found there. The rest was chosen overnight in the
developer's absence, all `[draft]`:
- Her resource is `oldhamite`, under the bright hollows (or `hollow dust`, stripped by the regolith harvester, sixteen for one): samarium and
  cobalt, sintered into the `samarium-cobalt magnet` that robots take, and `sulfide ceramic`.
- Her first machine is the `solar furnace`: no fuel, wire or air, only open sky. Its heat is what 110 suns balance there
  (Stefan-Boltzmann), so it makes 970 C at home and on Luna and 1720 C on Mercury, and the works at 1650 C run nowhere else. No rule names Mercury.
- Silicon panels lose 0.45 % a degree over 60 C: nothing changes at home, on Luna or on Mars; at Mercury a panel gives about what it gives at home. The
  `solar dish` (4 m2, a quarter made current, needs the ceramic) does not lose: 9 kW there, 1.4 kW at home.
- Her danger is her day. The `mirror suit` (a space suit in aluminium with a cooler) lasts a quarter of an hour at noon and most of an hour by night, on its
  battery; the space suit cools for five minutes there (ADR 0709, 2026-12-26).
Nothing new is saved or sent. Block ids 2900 to 2999 are Mercury's. Alternatives rejected: a rule that names the body (no fakes); a boiler run by mirrors
(no water there to spare). Open: every number, once played.

### Luna's industry: helium-3, thorium and titanium run what comes after her [0561, 2026-12-22]
The developer's calls: land on a new body, place newly unlocked machines, ship its one resource home for a better ship; helium-3 from Luna
feeds the fusion engine that opens the outer planets. The rest was chosen overnight in the developer's absence, all `[draft]`:
- On Luna: a `regolith harvester` strips 25 x 25 m of dust 4 deep into what stands behind it (never under anything built); a `helium
  extractor` bakes it, 8 blocks at a time, or sinters plain dust into building blocks. Fires do not burn there, so all of it runs by wire.
- Her long night is answered by a `thorium reactor` (3 x 3 x 3, 100 kW): fuel rods of her thorium and a little uranium from home.
- At home: `superconducting cable` (10 MW) from her rare earths, titanium from her ilmenite, and the `fusion reactor` (5 x 5 x 3, 2 MW) on
  cells of 64 helium-3. Its casings also make the `fusion drive core`, the ship's fusion engine's heart (in the rocket works since 2026-12-22).
- A reactor is a `dynamo` row whose block is a driven furnace: it gives power while it has fuel, burns only for the share its network asks,
  and warms its casing by a share of what it gives (thorium all of it, fusion a tenth), so a thorium reactor wants water cooling.
- Where there is no air: vacuum machines need no pump, and a machine sheds its heat to what it faces, over 100 C at Luna's noon, so it stops
  in the open by day; under a roof it works at -20 C. The harvester, made for the open, never heats.
- A `habitat air unit` keeps a sealed room (4096 cells at most) at 20 C and breathable: 0.28 kg of oxygen a cubic metre when it is sealed,
  from tanks in it, so an open door costs a room's air and two doors make an airlock by themselves. Crops grow in it.
- The `lunar armour` (the developer's call: a space suit that gives a limited creative flight on helium-3, made with superconducting
  material) is one piece in the chest's slot. Its helium-3 is its battery: 64 give ten minutes in the air. The limits: 10 m/s, the fastest hit
  that does no harm; 400 m over sea level, so it clears the mountains but is no way round a rocket; it lands when the helium is out.
- The `mass driver` (an interface behind eight `driver coil`s in a line; 100 kW) throws a stack every ten seconds from a body with no air into a
  powered `cargo catcher` on another, for no fuel: the steady bulk flow of raw material home that cargo rockets, which go both ways and carry
  anything, are not for. The cargo arrives at once, so nothing in flight is saved; several catchers fill in order, no addresses yet.
Nothing new is saved. The wire is raised to 0x7A_002B for a shot seen and heard (`Event::Shot`). Block ids 2500 to 2599 are Luna's.
Alternatives rejected: a bloomery's helium recipe taken away (worlds use it); a reactor that burns a rod at one fixed rate (wasteful by day,
and a lamp would cost as much as a smelter). Open: every number, once played.

## The first machines

### A water wheel, a shaft, a crusher and chutes [0374, 2026-12-05]
The roadmap's "one line that turns ore into ingots with no ape touching it" (ADR 0301), on the developer's three calls.
- **Shafts** (`data/shafts.toml`, `engine::shaft`; networks.md "Shafts and cogs"): a part is a block and a kind,
  `wheel` (radius, paddle width, dip), `shaft` or `load` (torque, speed), each with its inertia and friction. Wheels
  and shafts join only along their axle (their `turn`'s grid axis; a place turns them to run along the look,
  `edit::facing`, twins `water wheel 1`, `wooden shaft 1`); a load joins on its four sides; nothing joins up or down.
  A network has one speed: each tick (wheels' torque - working loads' torque - friction) / inertia is its change,
  standing still until the drive passes what holds it, never backwards. Work balances exactly (powers at the step's
  mean speed; a clutch's loss when networks join, and a removed part's spin, booked to friction):
  put = used + friction + spin (`Server::shaft_ledger`).
- **The wheel's torque** is the stream on its paddles: rho x width x min(depth, dip) x (v - u)|v - u| x radius, u
  the paddles' speed (a flat plate's drag; most power near a third of the stream's speed, braking past it). The
  stream comes from the map's river under the wheel's cell (`Body::river_at`: its flow per metre of width q and its
  fall S) by Manning's formula for a wide channel (n 0.035): depth (q n / sqrt S)^(3/5), speed q / depth
  (`World::stream`), where water stands in the block's lower half; still water, a lake or the dry give nothing.
  Each wheel looks once a second.
- **The crusher** is a furnace row with `driven = true` (`FurnaceDef::driven`): no fuel slot, no fire, no air; its works
  (`machine = "crusher"`) count `drive` of each second, the shaft's speed over its own (0.5 rad/s), at most 1
  (`shaft::rate`, `Furnace::step`'s new `drive`). It loads its shaft 300 N m while it has work (150 W at full rate;
  taste default: one good wheel in a brisk stream runs one at full rate, a gentle stream a share, a slow one not at
  all). Crushing a rubble block of chalcopyrite, malachite, cassiterite or hematite gives two `crushed <ore>` (20 kg
  each), each melting into the ingot a whole rubble gave: **twice the metal** (taste default). One input may now melt
  in two machines (the crusher and the crucible), never twice in one.
- **Chutes**: every half second the top chute of each stack of chutes passes one item from the holder over it (a
  chest, any slot in order; a furnace's out slot) to the holder under the stack (a chest: onto its stack, else an
  empty slot; a furnace: a fuel into the fuel slot, else the first input, by `furnace::fits`). Nothing is made or lost.
- **Wire**: `ToClient::Turning(Vec<(Block, bool)>)` (last of the variants): the parts that start or stop turning (from
  0.05 rad/s), to everyone, and all turning to a joining client; the client draws them in their `working` state.
  `PROTOCOL` 0x7A_0002. **New format:** `data/shafts.toml`.
- **Rows**: blocks 346 to 351 (`water wheel` and twin, `wooden shaft` and twin, `crusher`, `chute`), their grid
  recipes at a workbench, `driven` on the crusher's furnace row, eight melts, four items. Models by
  `tools/paint_machines.py` (drafts): the wheel and the shaft turn, the crusher's roller turns (0391).
Shortcuts: networks are found again by a flood after an edit (as `power`'s), not the shared graph; no gear ratios (0398's gearbox turns corners), vertical
shafts or networks across a face seam; speeds are not saved; the rain's extra flow is not added to a wheel's stream;
the clip turns at one speed whatever the shaft's; chutes pass down only, one item a pass, never into an alloy's
second input, never from or to the ground's piles.
Open: the steel multiblock boiler (0384); belts; gears and their ratios; whether crushing should double.

### Connected looks: a model's link parts show where its neighbour is joined [0377, 2026-12-06]
A model part named `link+x`, `link-x`, `link+z` or `link-z` (the side of the model as drawn at turn 0), and every part
under it, is drawn only while the neighbour on that side is joined to the block (`engine::links::linked`, one rule
for every network: shafts by `shaft::linked`, the networks' own rule; pipes and belts add theirs there). The world
(client `models::linked_sides`, placed blocks only) and the guide screen (its diorama's cells) both draw so; in hand,
in a pile or as an icon none shows. First looks: a bolted coupling on a shaft's or a wheel's joined end, a coupling on
the crusher's own shaft (0391). The shaft's and the wheel's bodies are turned a quarter onto the model's z
(their axle had been drawn across the way it joins, since a block's turn points the model's +z, `edit::TURNS`).
Alternatives rejected: a block row per combination of sides (16 rows a machine, every network's rule in the data).

### A machine's works are a category of their own [0382, 2026-12-06]
The recipe viewer gives a machine that runs works of its own (`RECIPES::machine`: the crusher, the electrolyser) a
category of its own, named for it ("Crusher, turned by a shaft"; the machine is its one catalyst), instead of listing
its works under the coolest furnace hot enough for their heat (bugs/2026-12-06_15-09-02: crushing chalcopyrite rubble
read "Campfire, to 600 °C", so nothing said a crusher took it). Machines come after the fires and the crucible in the
tabs, in `data/recipes.toml`'s furnace order.

### A model's outline, and a thing's panel picture, are the model's own [0383, 2026-12-06]
The outline round the block aimed at is the box the model's bounds at rest make in its cell, leaned and turned as the
model is drawn (`hud::model_ghost`, `models::lean`), when that box is smaller than the cell; a model that fills its cell
keeps the cell's box (bugs/2026-12-06_15-05-21: an aimed coal torch stood in a whole cell's box, fifteen times the
torch). The look-at panel's swatch draws the picture of the model of the thing aimed at when it has one, ahead of the
block its item's look is (`Looked::model`, `models::picture`; bugs/2026-12-06_15-01-30: the reeds' panel showed a grass
block). The reeds, the flowers and the wild crops being models now (0379) is what the panel follows.

### The portable boiler: the first power that is not a stream [0384, 2026-12-07]
The developer dropped the work on making water drive the wheel ("go directly for a simple steam boiler") and set this
one: called "Portable Boiler", the first and cheapest, of bronze, "only enough to power 1 or 2 small machines". The
wheel stays in the game as it is.
- **One block** that is firebox, boiler and piston: no pipes. It is a furnace row (`[[furnace]]` `portable boiler`) whose
  one work, `boil water for steam`, boils a full bucket away in 600 s, unit by unit, and gives the empty one, and a
  shaft part of a new kind, `engine` (`data/shafts.toml`: `torque` standing, falling evenly to nothing at `speed`). A real
  shaft runs through it (the developer: "have the inside be a real shaft that is turning"), so it joins at its two ends
  and is turned as a shaft is (twin `portable boiler 1`). A block and a half tall ("make it taller"). It drives while that work runs (`Furnace::working`), so fuel, lighting, oxygen, chutes, the window and the
  save are the furnaces' own.
- **Numbers** (taste defaults but for the developer's one or two machines): 1000 N m, 1.5 rad/s: two crushers at full
  rate, three at about a quarter; 3 bronze ingots, a bucket and 3 stone; steam up in 20 s; 10 minutes a bucket.
- **Dry, it stops**; it does not burst. The design's bursting boiler is left for the big one.
- **Drawn** lit, turning or both: a machine's model may have the states `lit` and `turning` beside `working`
  (`Models::set_machine`); one without plays `working`, as before.
Shortcuts: the steam leaves the world's water (booked), it does not become the air's vapour; its top half block stands
in the cell over it, which stays free, so a chute there is drawn through its chimney.
Next, on the developer's word: a **multiblock boiler of steel, much better** than this one. There is no steel yet.

### The crusher's own shaft [0391, 2026-12-07]
The developer: "improve crusher look and also imbed a shaft in its model that automatically connects with a shaft u place
next to it and also gets its rotation". The crusher is a toothed iron roller on an oak shaft that runs through an open
frame, a hopper over it and a stone trough under it.
- **It lines up by itself**: its model is turned to the way it is joined (`engine::links::turn`), the world's and the
  guide's; no twin block, so a crusher placed before its shaft, or in an old save, lines up too. Joined both ways at once
  its shaft lies along the grid's i and the other way shows an iron housing.
- **It turns with the line**: everything on a shaft's line is drawn on one clock, so a part joined later is in step.
Shortcut: the clip turns at one speed whatever the shaft's, as before (0374).

### The gearbox and the sawmill [0398, 2026-12-08]
The developer: "time to add more rotation machinery", naming none; these two are picked from `progression.md`'s list.
- **The gearbox first, because shafts only ran straight**: shaft kind `gearbox`, joined on its four sides, at one speed with
  everything on the line. Its model never turns; an axle runs out to a side only where a shaft is joined there.
  Its look is the developer's picture of a clockwork cube: solid toothed wheels on every side and on top in an old
  copper frame, an iron socket a side where a shaft goes in. A model may hold 192 boxes for it (`MAX_BOXES`, was 64; 320 since the nav table shows a globe a world).
- **The sawmill** is the crusher's pattern: a `driven` furnace row, a melt a kind of log, a load in `data/shafts.toml`. It
  gives the hand saw's 4 planks a log and no more: a plank weighs a quarter of a log, and no work may make matter
  (`recipes::masses`). What it saves is the saw's wear and the hands.
- **Rotation is told in watts "by shaft"** (the developer, 2026-12-08, after a try in pascals): the look-at panel says "Gives
  up to 375 W by shaft" on a portable boiler and "Takes 150 W by shaft" on a crusher or a sawmill. One unit with
  electricity, so a dynamo's two sides compare; an electric machine will say "by wire". Pascals are for real pressure.
- **Numbers** (taste defaults): the sawmill 200 N m at 0.75 rad/s, 3 s a log; a portable boiler runs it beside a crusher.
Shortcuts: no gear ratio (speed for force) and no upright shaft yet; a machine's window says "Working", not what it does.

### The Steam Age up to the first circuit; the trip hammer [0399, 2026-12-08]
The developer agreed the order from the portable boiler on: trip hammer (plates), wire drawer, glass, lead and solder,
bellows and blast furnace (steel), the steel multiblock boiler, the dynamo, the first circuit. With it:
- **Steel is made in the Steam Age**, its blast furnace blown by bellows on a shaft: the steel boiler needs it. The design had
  it after electricity.
- **The first circuit is a vacuum tube's**: a plank board, copper wire, solder (lead and tin), a glass tube. Silicon is the second.
- **The solar panel will need silicon**, so glass does not skip the dynamo (done with the glass). Silicon comes only from regolith yet,
  at 29 GJ a batch: a way to win it from Terra's sand is owed before the panel can be made there. The electrolyser moves to a circuit when there is one.
- **No lodestone**: a dynamo is an iron core wound with copper, as the first real ones were.
- **The trip hammer, built**: the crusher's pattern (a `driven` furnace row, a load of 150 W, a melt a metal). An ingot of copper,
  bronze or iron gives a plate of its weight in 4 s at full rate (taste default). Three cams on its shaft lift the head,
  three strikes a turn, each heard (`hammer.strike`, the clip's event). It strikes whenever its shaft turns, with work or without.
  Its model is about 2 m long (the developer: a model may be taller and wider than its block); only its own cell is solid.
- **Iron plates** make the empty tank, the electric flywheel and the electrolyser, in place of as many ingots. The portable
  boiler keeps its ingots: it drives the hammer.
- **The wire drawer, built** the same day: the same pattern, 150 W. A copper plate gives two coils of copper wire in 4 s (taste
  default). The cable and the lamp are made of wire now, so a block of cable takes half the copper it did. Its drum on the
  shaft pulls wire off a reel through a die whenever the shaft turns. Copper only: no other metal's wire has a use.
- **Glass, built**: 4 sand and 1 limestone rubble give 3 glass in the bloomery (taste default; no soda). The telescope takes a lens of
  it in place of one of its three ingots.
- **Bellows and the blast furnace, built**: the bellows are a load of 150 W with no window, at work while a fire beside them burns.
  A furnace row's `blast = ["bellows", 300]` says what blows it and how much hotter its fuel then burns, at their full
  rate: charcoal's 1450 C goes to the furnace's 1600, past iron's melting point, from a third of that rate (300, not 200: the
  review, a line with two crushers on it burned charcoal and made nothing). While they stand it lights no fuel for steel. They blow a blast furnace on any of their four
  sides. Not blown, it is a bloomery. **Steel** is one iron ingot in 12 s (taste default), with no limestone: a chute fills
  only the first input, and the line must run untouched. A steel ingot beats into a steel plate.
  Steel has a cast block and a molten form as iron has (melting at 1480 C: 0.8 % carbon); neither has a recipe.
- **Machines take stone rubble**: the crusher, the portable boiler and the blast furnace asked for stone, which a survival dig
  never gives (ADR 0093). A test now holds every recipe to what can be had. The bloomery's window shows its second input
  (glass could not be put in by hand). Since 2026-12-14 they take the rubble of any bedrock: a bot that played
  the age found plain stone under 4.6 % of the land, 1.6 km from the spawn of seed 1337, with granite 121 m away.
- **The chute has a model** (the developer asked what that block was): a pipe of boards, a funnel on top and an iron spout below.
  Chutes one on another are drawn as one pipe: `links::linked` joins them, and a model part named `open+y` is drawn only
  while that side is not joined, the other way round from `link+y`.

### The Steam Age made longer: armour, steam gear and a factory on shafts [0402, 2026-12-08]
The developer asked what the age misses, named copper armour, intermediate steps and a steam jetpack with little steam that flies only
20 blocks over the ground, wanted more, and agreed the list in `docs/plans/steam-age.md`, to be built in its order. It takes more
than the 4 hours `progression.md` gave the age; the steam gear and the minecarts stay off the road to electricity.
- **Parts, built**: copper pipe, bronze cog, blown glass, pressure gauge and pressure tank, each for more than one thing. The gearbox and
  the wire drawer take cogs, the bellows a pipe.
- **Plates by hand, built**: a hammer over a copper or bronze ingot, worn a use a plate (a grid keeps weight, so none is lost). The trip
  hammer needs iron: without this copper armour would come after it.
- **Packs, built**: basket, hide pack and frame pack had no recipe; each is made round the one before.
- **Steel tools, built**: iron's grade, 8.0 fast and 1600 uses (taste default). Grade 4 stays for core mining (0284).
- **Copper armour, built**: a leather piece and copper plates (14 a set), worn in the clothes' slots and as warm as the leather. Each piece's
  `armour` is a share off a bite or a falling rock, the set a third; nothing off a fall, fire, cold or bad air. It does not wear
  out (taste default).
- **Wolves, built**: packs of 2 or 3 in the colder lands. By day they leave a player alone; at night one they see within 18 m is charged unless a
  fire burns within 8 m of them (a campfire or a furnace; not a torch). Struck, the whole pack charges. They run a little slower than a sprint, so one can get away while
  not hungry (taste defaults).
- **Steam tank and jetpack, built**: worn in the pack's slot, so one flies or carries more. The stack's payload counts the physics steps of
  steam used (0 full). The jetpack pushes 12 s while jump is held in the air, at most 6 m/s up, and fades out over the last 3 of 20
  blocks above the solid ground or fluid straight below. Out of steam one falls, and the fall hurts as any: its price. The server
  counts the steam and sets `Input::jet` itself; it is not on the wire. Worn within 2.5 m of a boiler with steam up it fills in 8 s
  for a tenth of a bucket. Others see it on the back (`net::Player::wear` has a fifth place, a new `PROTOCOL`) and its steam
  (`Event::Jet`). All numbers are taste defaults.
- **Steam drill, built**: a pick of iron's grade at twice steel's speed, 4000 uses, that also goes through the rubble its rock leaves. Each
  block takes 0.1 s of the steam worn (a steam tank digs 200, a jetpack 120); with none it is a bare hand (taste defaults).
- **Grapple gun, built**: hold the place button; the hook holds a solid block within 24 m and draws the player in at up to 14 m/s, onto it where there
  is room to stand, else to hang from it. Steam by the second of pull, none hanging; being drawn into a wall does not hurt. The server
  trusts the block the client names within 32 m (no line of sight asked), as it collides the way there. The hook is told by
  the step it starts at (`ToServer::Hook`), so both sides pull the same steps and nothing is corrected; `Input`'s bytes are as they
  were (reach, speed and steam are taste defaults).
- **Steel boiler, built**: the first machine of many blocks: 26 casings and its interface (0455), 3 x 3 x 3, which the server swaps for formed blocks when the last
  one is placed and back when one goes (`engine::boiler`); a formed block drops what was placed. Another such machine gets its own rule
  beside it. 3000 W against the portable one's 375, for twice the water. Its pressure is its heat (180 C is 10 bar, 212 C 20), so nothing
  new is saved: steam not used, and a fire under no water, raise it, and at 20 bar it bursts: half its casings lost, up to the whole
  of a bare player's health beside it, nothing but itself broken. A safety valve makes it safe for good. Only this
  boiler bursts; the portable one stays the safe first one (taste defaults).
- **Pump, built**: a load of 75 W beside either boiler; it tops up the bucket from water up to 8 blocks under it or beside it. No pipes: the
  boiler stands by its water.
- **Upright shafts, step gear, clutch, flywheel, built**: an upright shaft is no item of its own, the wooden one stands on a gearbox or another upright one
  (so a gearbox on a gearbox is joined now). Each part of a network has a ratio to its speed, and gives its torque, friction and inertia
  through it; a ring that does not agree stands. One gear, two to one, put in a row for more. The clutch is a door's pair: open, it is
  no part. The flywheel weighs far more than its size (taste default). `ToClient::Turning` tells a pace in doublings, not on or off,
  and each pace has one clock, so a line turns in step.
- **Conveyor, built** (what it carries and how: replaced by 0556): a part of the shaft line joined on its four sides, its speed the line's pace. The stacks on it are the loose bodies of ADR 0341, carried by friction:
  the solver's ground has a speed there, and a pull to the belt's middle. A player rides by the same `World::turning` on both sides. It takes
  from a holder behind and gives to one ahead, 8 at a time, so a belt holds a body about every 2 m and not one an item (taste default).
- **Steam digger, built**: a 3 x 3 hole, 64 deep, into a chest beside it, rock as its rubble; it digs nothing that holds things. What it has bored is read off
  the world, so nothing is saved. The rod and its bit are drawn by the client down the dug cells, no blocks (depth, width and speed
  are taste defaults).
- **Rails and carts, built**: a rail's block is its shape (straight, bend, slope), which the server turns to meet the rails beside it when one is laid. The
  driven rail is a part of the shaft line: it pulls a cart the way it goes, from rest the way it points, and its line standing it brakes; level only.
  A cart is a place on a rail and a speed along it, stepped by the server, not a rigid body: it never leaves the track, and a line costs next to nothing.
  A slope takes 3 m/s2, far less than gravity, so a run off driven rails climbs about 7 blocks (taste default). One cart a cell, and an
  ore cart's slots are a chest's under the cell it is in, so every machine that knows a chest knows it, and a save already did. The carts are in the
  save after the scars (a bit of the bodies' `next`). Protocol 0x7A_0008.
- **Electricity and the first circuit, built**: the dynamo is a load of the shaft line and a source of the electric network of ADR 0365 at once. It loads its
  shaft only while its network wants power (a lamp, a machine with work, a store not full), and then whole: what is not used is lost. A machine with works that is a `use` of
  `data/power.toml` runs at the share of its power it gets; a lamp still needs all of it. The vacuum pump is the first. Its 100 W lets one dynamo behind one
  step gear run it and a lamp (taste default). Lead is got as tin is, and has its molten form and its block. The first circuit in a world ends the Steam Age, told in the
  chat; nothing is locked behind it yet. The copper cable and the electric lamp have models now, a cable's arms to what it joins;
  both stay solid, so a cable through a wall still keeps water and gas out. A time warp hurries neither a dynamo's charge nor a machine's draw.

### Recipes set right: forged iron, a charcoal a log, sawn shafts, a fibre bedroll [0409, 2026-12-09]
The developer's calls after a review of every recipe:
- **Iron and steel tools are forged:** each takes a hammer (copper, bronze, iron or steel; the hammer being made
  takes any other) in its grid, kept and worn a use, as the saw over a log. Copper and bronze are cast; nothing is
  shaped by hand any more.
- **A log chars to one charcoal**, not two: two burned 60 s at 1450 C against the log's 40 s at 1150 C, heat from
  nothing.
- **The steel firebox has a grate of iron plate** where it had two bronze cogs: it has no moving parts.
- **Wooden shafts are sawn:** two planks make two (were two logs, four, by hand before the saw).
- **The fibre bedroll** (block 419): six plant fibre at the workbench, one cell, lain on it is Home as a bed is; the
  first place to sleep before the saw (a bed needs planks). Its model a tied pallet whose top is the seat's height.
- Steel kept as it was: its carbon is its fuel's. Blown, only coal (1600 C) and charcoal (1750 C) pass steel's 1540 C;
  a log's 1450 C does not. A second input of charcoal would have stopped a chute feeding it (a chute puts a fuel in the
  fuel slot). A test holds that no fuel without carbon makes steel.
Open: rubber (rubber trees, latex, insulated cable), leaf decay and saplings are the next round.

### Rubber: the rubber tree, tapped latex, insulated cable [0412, 2026-12-09]
The developer: "let's add rubber trees". The `rubber tree` (a plant row, shape round, 9 to 15 blocks, its own `rubber log`
420 and evergreen `rubber leaves` 421) grows in the rain forest only (0.06 of its spots, the jungle tree's share 0.34 to
0.30), where the year's mean is 20 C or more. A knife (any) struck on a rubber log (the place button, R) taps a
`latex` (0.5 kg) into the pack, the tree kept, a use of the knife, one every `items::TAP_WAIT_S` (2 s, a taste default).
Two latex cure in any fire at 120 C to a `rubber` (1 kg). `copper cable` is three coils over a rubber (was three coils
alone, a renamed wire). The rubber log is a log as the others: bench, planks, charcoal, fuel, the sawmill.
Alternatives rejected: latex cut from a felled log at the bench (a grid keeps matter: a latex would have weighed a
quarter of a 600 kg log); vulcanising (no sulphur yet: a shortcut).
Open: leaf decay and saplings (the developer: "we will need leaf decay like mc and saplings then").

### Power: multiblocks in data, fuel by energy, pipes, and wires with a flow [0414, 2026-12-09]
The developer's calls, on `docs/research/multiblocks-and-electricity.md`. **Decided, not built**: built in the order of
`docs/plans/power.md`, and until a part is built the entries above say what the game does.
- **Multiblocks** are a fixed pattern in a data file, with **ports**: a cell that takes one of several pieces. They form as the steel
  boiler does (0402: placed blocks swapped for formed ones by the edit that completes the shape, nothing saved, nothing a tick). The
  steel boiler's shape moves out of `engine::boiler` into that file with the first of them.
- **The steel boiler's water comes by pipe**, and the pipes are built first and whole: `networks.md`'s (pressure, temperature, steam in
  them, a burst), not a simple first kind.
- **Its wire leaves by a generator piece** in an axle port: its 3000 W less the dynamo's sixth, 2500 W; the other end may stay a
  shaft. It stays 1 % of its 300 kW fire.
- **Fuel is an energy, in every furnace**: an item's joules over the fire's power (`hrr`) is how long it burns. **Built, 2026-12-09**
  (`data/recipes.toml`'s fuel rows carry `energy`, J, where they had `seconds`; `Furnace::light`): the energy is the real heat of
  burning of what the item stands for, over the world's 300 (`HEAT_PACE` x `LIGHT`: what stored heat holds back runs 300 times
  real), not of its `mass`, which is a hand's weight. A log 37 MJ (a cubic metre of oak), charcoal 17.5 MJ (what charring leaves of
  that log), a coal lump 60 MJ (half a block of coal); a stick 7.4 MJ and tinder 2.8 MJ are taste defaults, their old share of a
  log. So a log burns 31 min in the campfire (20 kW; 15 min at 40 kW since 0471), 8 in the bloomery and the portable boiler (75 kW), 4 in the blast furnace
  (150 kW), 2 in the steel boiler (300 kW), where every fuel had one time in every fire (a log 40 s). An electric furnace has a
  power too (the electrolyser 75 kW, burning its hearth's fuel). A fire saved burning keeps its seconds.
- **The water a boiler boils follows its fire's heat** (a block in about 45 s at the steel boiler's full fire), and its steam goes to
  the air's water.
- **Wires**: one voltage (0303), and the player is shown watts only. Supply against demand is one share a network: every machine slows
  alike and lamps dim. Each cable run carries a flow, loses by copper's real resistance and is limited by its thickness. Three
  cables from the start: thin (today's, 1.5 mm2, 3.6 kW), thick (16 mm2, 18 kW) and a bus bar (150 mm2, 72 kW). A cable over its limit
  heats, melts and can set fire to what burns beside it. A ring of cable is solved, not left idle.
Alternatives rejected: a machine placed whole, and a free size of shell; an intake in the boiler's wall, and simple pipes first; a
rating a network; a breaker that trips with nothing lost; a tree-only solver whose ring's last cable carries nothing.
Replaces, as each part is built: 0402's boiler shape in Rust and its "no pipes"; `engine::power`'s lamps
first, lamps lit all or nothing, no loss and no limit; `networks.md`'s proposal of trees only.
Open: the ring solver (a spike: the tree's one pass plus one unknown a ring, against relaxation); the voltage behind the watts (240 V,
never shown); how fast a cable heats and what its fire catches; whether the portable boiler's bucket follows its fire's heat too.
### The crusher takes three rubble and gives four [0415, 2026-12-09]
The developer: "Make the crusher intake 3 and output 4 so it doesn't break progress as much". Every crush work takes 3
rubble of an ore and gives 4 crushed ore (was 1 and 2), each still melting to an ingot: a third more metal than by
hand, not twice (ore-budget.md planned x1.5 for "crushed first"). A crushed ore weighs 30 kg (was 20), the rubble's
weight kept; a work's seconds are three times as long, so a rubble takes as long as before.

### The copper pipe is a block that carries counted water [0418, 2026-12-09]
The first built line of ADR 0414's pipes (`docs/plans/power.md`, part 2), after the spike `prototypes/pipe-links`.
- **The pipe is a block** (`copper pipe`, 433), no longer an item: a block and an item may not share a name, as with
  the cable. Recipes and the journal name it as before. A save that holds copper pipe items loads them as the block
  (`save.rs`: a saved item name that is now a block's maps to the block).
- **Its water is the world's water** (`engine::pipes`): the units of `liquid.rs`, on its scheme, every pipe block a
  node joined to the pipes on its six faces. A pipe holds a sixteenth of a block (256 units) full; its head is its
  height and its fill, and rises steeply over full at the water's stiffness. Integers only, the cells sorted.
- **Its own drag.** A link loses a sixteenth of its speed a step (`DRAG`), where open water loses 1/512: at the
  water's own a column fed at 10 blocks of head rang up past 11 and stayed there. The price, summed by hand and not measured: a level
  line of 100 blocks at 10 blocks of head carries about 66 units a second, half of what one pump lifts. A taste number.
- **The pump** fills a thirsty boiler beside it first, as before; with none it pushes what it lifts into a pipe on any
  face, up to 10 blocks of head over itself (`PUMP_HEAD`, a taste default). **A boiler** beside any pipe drinks from it
  once a second.
- **Nothing is lost.** The pipes' units are in the water ledger and in the save (a tail under `PIPES_BIT`; an older
  save loads with dry pipes); a pipe dug pours its water out where it lay, or books it removed where the water there
  takes none.
- **Seen:** looking at a pipe tells its fill and its pressure over the air's. On the wire `ToClient::Pipes`, the last
  variant, sent to everyone once a second for the pipes that changed and in full on join.
- Accepted (the review): a link's speed is not saved, and the network is built again after any pipe edit, so every
  flow starts from rest then and after a load; no unit is in it, and a flow is back within a second at this drag. A
  pipe taken away by something that is no edit would stay in the network with its water still counted, as a cable does.
- Not yet: valves, heat, steam and bursting (the next lines of part 2); a pipe's open face does not leak. The tank: 0421.

### Building and decorating: turned twins, fences that join, no journal page [0419, 2026-12-09]
The developer's call (2026-12-09): "more building fun", and none of it in the journal ("it will get cluttered").
Building things are block rows with a model, as the door (0213): their state is their block id, so a save and the
wire carry nothing new. Four row keys in `data/blocks.toml`, each general:
- `turns = [ids]`: the row's turned twins are made from it at load (`blocks::with_turns`): `<name> 1` to `<name> 3`
  with those ids (one id: the row lies along i, its twin along j), turned k quarter turns, dropping what the row
  drops or the row, their pair (`opens`, `above`) the same turn of the row's pair. Such a row is placed facing the
  look (`edit::facing`, `Def::faces`). A twin's name and id are what a save holds: never renumber or reorder them.
- `fence = true`: it joins sideways (`links::linked`, the models' `link+x` parts) to another fence and to a whole
  solid block that is not seen through, among placed blocks only (generated ground joins nothing, as for shafts);
  and it is no ledge (`phys::ledge`): no animal and no auto jump hops onto it.
- `decor = true`: the journal makes no recipe page for it (`Journal::with_recipes`), and a test refuses a journal
  entry about one; the recipe viewer still lists it. Every row of this work has it; rows before it do not.
- `swing = "<family>"`: a swing plays `open.<family>` into the twin that is not solid and `close.<family>` into the
  solid one (`edit::swing_sound`); without it the place sound, as the first door.
Ids from 600 (the rows before end at 421; another branch was adding blocks at the same time).
Family 1, fences and openings: wooden fence, wattle fence, palisade, stone wall, copper and iron railing (fences);
wooden and wattle gate (two leaves, `opens`, one twin); wooden trapdoor and iron hatch (the cell's lid at its top,
hinged on the side faced; open it hangs down that side and is `climb`ed as a ladder; three twins); iron ladder.
Family 2, doors and windows (2026-12-09, ids 644 to 698): every door is two blocks tall (0215) and now faces the way
it is placed, the wooden one too (three twins a row; a door standing in an old save keeps its one way); iron door (a
barred window in its top half), sliding door (two paper screens that slide to one side); glass pane (one twin);
wooden window and wooden shutter (two leaves, swing open and are then walked through); iron bars (a fence). A swing
sounds by material: `door`, `iron`, `slide`, `shutter`, `window`. Glass in a model is clear pixels (the models' cut-out).
Family 3, things that hold things (2026-12-09, ids 702 to 712): a fifth row key, `shows = [[x, y, z, scale], ...]`
(at most four): the places in its model's cell where a holder shows what it holds, a slot a place, turned with the
row. The place button puts one of the stack in hand into its first free slot; with the hand empty or the holder
full it gives the last one back (`Server::hold`). No new format: the server keeps the slots under the holder's cell
among the chests' (`chests`, so a save holds them as a chest's and they lie there when the holder is dug) and tells
every client as a pile's slots under that cell (`ToClient::Piles`, on a change and on joining); the client draws
them at the row's places instead of in a pile's corners (`piles::lay`). It is no pile: nobody walking by picks it
up. Flower pot (1), planter (3), wall shelf (3), display stand (1), tool rack (3), open crate (4); any item goes on
any of them, drawn as it lies in a pile (a block's model, a sapling, stands).
Alternatives rejected for family 3: a row a plant in a pot (only plants, a row each); a new message and a new save
field for what is shown (two formats for what a pile's message already says).
Alternatives rejected: a state beside the block id (a new field in saves and deltas for what ids already say);
one row a turn written out (the ladder's way: 26 rows more for this family alone).
Open: every one collides as its whole cell, so a fence is a block wide to a body and is jumped onto with the jump
key; a cell's shape less than a block comes with the block cutter's shaped cells, then a fence takes a shape there.

Family 4, signs and cloth (2026-12-09, ids 713 to 746). Signs: a sixth row key, `sign = [x, y, z, width, thick]`,
the middle of the board's face toward the one who placed it, the text's width in metres and the board's thickness
when its back is written too. Since 2026-12-26 a sign put down by hand or used opens a page to type on (client `signs`), sent for its
cell (`ToServer::Sign`), wherever the look is by then. `/sign a|b` (anyone's, no spectator's) writes the sign the look falls on within a bench's reach: four lines
of sixteen characters, printable ASCII only, cut and cleaned by the server (`engine::signs`). No new format: the
text is kept and told as a holder's things are, eight bytes a slot in the payload of a stack of the sign's own
block; such a stack is no thing (`signs::is_text`: not counted, not laid down when the sign is dug). The client
draws each character as a rectangle between its square's projected corners on the 2D layer (a shortcut: no
keystone, nothing in the world covers it but opaque blocks, tested along one ray), up to 16 m. Cloth: a model
with a state `wind` plays its clip on one clock that runs at the wind's pace where the camera is (the air's wind
the plants sway by; half pace in still air, two and a half times at most), each cell a little out of step. The
wind's direction turns nothing: a flag flies the way it was placed. A curtain is a swing (`cloth` sounds), shut
it is solid. Defaults taken, the developer's to overrule: one ink, undyed linen with a red band, any player may
rewrite any sign.

Family 5, light and furniture (2026-12-09, ids 747 to 773): rows and models only, on keys that were there
(`light`, `flame`, `hangs`, `seat`). Seven lights (candle, lantern, hanging lantern, wall sconce,
chandelier, lamp post, fireplace; the brazier was taken out, 0422), those with an open fire playing the torch's flame at their model's points and
out under water; six pieces of furniture (stool, bench, armchair: seats; bookshelf, rug, side table). The lights
are weaker than the lamp block on purpose (0.2 to 0.6 of it): several stand in one room and their light adds up.
Decoration gives nothing but its look and its light; a candle or lantern stands on the floor or a full block, not
on a table's top (a table's cell is taller than the table).

Family 6, things the world moves, and factory dressing (2026-12-09, ids 774 to 796). The moving is the model's
own, read by the client alone (nothing on the wire, nothing saved): a state `vane` is held at the clip time that
turns the part into the wind's bearing at its cell (`models::bearing`), with a gust's wobble; `wind` (family 4's)
also swings the chimes, whose clip's events ring them, so they ring with the wind's pace; `over fire` plays (a
chimney cap's smoke) while a flame that is not out or a cell in a working state is under it, down through at
most six cells of air and models, a plain solid block ending the flue (`models::over_fire`); `placed` turns the
fan, trembles the gauge's needle and swings the clock, which ticks. (The sundial was taken out, 0422.) The clock shows no time and the gauge no pressure: looks only.

### Carpets join; the bedroll is two cells and lies low [0435, 2026-12-10]
A row with `carpet = true` (the rug) joins sideways to its own row (`links::linked`, as a fence's rails, 0419), and its
model draws a side's border (`open±x`, `open±z`) only while that side is not joined and the field to the cell's edge
(`link±x`, `link±z`) while it is: rugs side by side are one carpet, bordered round the outside (the developer's call).
The fibre bedroll places a foot and a head half as the bed does (`head`, 0287): rows 820 to 827 `bedroll foot/head`
and turns, dropping the bedroll; a row's `seat_h` (metres in its cell, default `phys::SEAT_H`) is where it is lain or
sat on, 0.125 for the bedroll (the developer: "2 block long and less chunky"). The one-cell row stays for old saves.

### A light on a chain hangs from the block over it [0428, 2026-12-09]
- A block row's `hung` (not solid, does not fall, not with `hangs`): the block hangs from the solid block over it
  alone (`fall::held_by`), is placed only under one, and drops as itself when that block goes, as a torch from its
  wall (ADR 0117). The hanging lantern and the chandelier have it: their models hang on a chain from the cell's top,
  and with no rule they stood anywhere and stayed in the air when the block over them was dug.
- A placement asks the rule of the block being placed (`held_by`), not of the air still in the cell, which had let
  any hanging block's placement be judged by the torch's rule.

### The BlockCutter: any shape cut from one block [0420, 2026-12-09]
- The developer's call (2026-12-09): a BlockCutter makes any shape from one block. Its window lists the presets
  (slab, stairs, vertical slab) and then the player's own named designs, each with a small picture; the block put in
  shows as a turnable model of 8 x 8 x 8 cubes in its own painting (the shape is kept at 16 a side, each cube 2 x 2 x 2
  of it: 16 a side was too fine to aim at, the developer, 2026-12-09); a click takes a cube away, shift-click its whole
  layer across the side clicked, Undo and Redo
  step through the history; the shape is turned a quarter about x, y or z and mirrored along each (the developer:
  "Add rotating and flipping inside the screen"), each one step of the same history; Save keeps a design by name;
  Craft uses the block up and gives the piece. The view turns by dragging, the shape by its own buttons in their
  own colour, so the two are not confused.
- Block `blockcutter` (701, window `cutter`, its model from `tools/paint_clutter.py`): a copper saw blade over three
  loose stone at a workbench, so the copper age. Its input is the crafting grid's first cell (`items::CRAFT_AT`): what
  is in it goes back to the pack when the window closes, as at a workbench.
- A piece is a cell id from `cut::BASE` (4096, past the block rows) up to the items' (0x8000): an entry of the world's
  table `World::cuts` (`Cut { block, turn, shape }`, the shape 4096 bits). `Registry::get` maps every such id to the
  row `cut block` (422: model `cut`, hardness 1, loose), so edits, the save, the wire, the mesher and the item code
  carry pieces as they are. The server makes an entry the first time a piece is cut or turned and tells every client
  (`ToClient::Cuts`, all of them at a join); entries are never removed. An item is the turn-0 entry's id.
- Placing a piece turns it a quarter to face the placer (`edit::look_turn`, as a bed's), as its own entry; digging it
  gives back the turn-0 piece. A piece collides as its boxes (`phys::cut_hits`): a slab is stood on half up, stairs
  are walked up, as the walk steps up half a block onto a piece (only onto a piece; elsewhere the step is unchanged).
- Defaults (the developer may change any): one block in gives one piece out, what was cut away is lost; only full
  solid opaque blocks that stay put can be cut (no liquid, plant, machine, falling block or piece); the designs are
  per player (by name, at most 64, a name at most 24 characters); a piece lets light through as any non-full block;
  a piece is aimed at as its whole cell; water takes it as a full solid.
- On disk: `<save>.cuts` beside the save (postcard: the table and the designs by player), as the herds' and charts'
  files are, so the save's layout is unchanged. Wire: `PROTOCOL` 0x7A_000A; `ToServer::Cut`, `ToServer::Design`,
  `ToClient::Cuts`, `ToClient::Designs` appended.
- Drawing: a piece in a cell is a model of painted boxes built when it is first in view (`models::cut_model`, each
  box's faces painted where they lie in the block, drawn at scale 2); a piece with no entry yet is the plain
  `data/models/cut.toml` cube. The window's view and pictures are cast on the CPU (`client::cutter`).
- Bots: `design <name> <shape>`, `cut <shape>`, `placecut dx dy dz`, `designs`; a shape is a preset or design name
  followed by `rx ry rz fx fy fz` steps.
- Open: a cut piece in hand and as an icon shows as the plain cut block, not its shape and material; the material cut
  away could come back as dust; a piece that holds water out (and light) by its shape.

### The pump is an offshore pump: two cells, its intake following the water down; the electric pump [0516, 2026-12-18]
The developer's call (2026-12-18): the pump is placed on the shore, two blocks long, its pump part over the water, and it must not
run dry when the lake it draws from drains a layer.
- **Two cells, as a bed** (0287's pair, `above`/`below` with 0419's `turns`): the `pump` (383, its base and the shaft's load, turned
  twins 1540 to 1542) and its `pump intake` (1543, twins 1544 to 1546) one cell on along its turn, which is the look's (`edit::facing`).
  The intake's cell must be free (air, no player) or nothing is placed; either half dug takes both and drops one pump. Not 0506's
  multiblock rows nor the chip fab's body (`cooling::fab_cells`): those are for shapes a player builds or a body of many cells; a pair
  already has placement, refusal, digging and drops. Nor a model wider than its cell: the cell over the water would stay free to build in.
- **Its water** (`Server::pump_water`): the first water down the column under the intake, through nothing solid but ice (its hose
  hangs to the lake's bed; a lake frozen over still feeds it, the block water freezes into, `fluids::melt_of`), at most **24 blocks** under it (`DEPTH`); so as a lake drains it finds the next layer down. 24, three times the old
  8: a lake or a flooded pit is rarely deeper, and further would empty a lake from a hill.
- **Deeper costs water, not shaft power** (taste default): full rate (a bucket in 30 s at full shaft speed) down to 8 blocks (`LIFT`),
  then 8 over the depth (a third at 24), the shaft's load the same: lifting water higher takes more work for the same flow (m g h).
- **Old saves**: a pump of an older save is the base turned 0 with no intake beside it; it draws as before, from its own column or one
  beside it up to 8 under it, through whatever is between, and is drawn along the shaft joined to it as before. A `pump intake` set by
  hand (`/place`, creative) in an old pump's +i cell becomes its intake, and digging the pump takes it with no drop; no placement
  makes one there (a turn-0 intake's base is that very cell), so left as it is.
- **Drawn by its turn**: a load that is half of a pair, its other half there, lies by its row's turn (`links::turn`), so base and
  intake line up; a shaft still joins it on any side (a load's rule, kept for old pumps joined along j), its collars showing only
  along its length. Pipes join every pump's base, turned or electric (`links::linked`).
- The intake's model (`pump intake`, a draft of `tools/paint_machines.py`): a riveted casing arm out of the pump and a copper hose a
  metre down to a strainer, below its cell (a model may leave its block).
- **The electric pump** (the developer, 2026-12-18; 1547, twins 1548 to 1550, its own `electric pump intake` 1551, twins 1552 to 1554,
  drawn as the pump's intake: a row is `below` one row only): the same pair and the same water (`pump_water`), driven by wire, not a
  shaft. A `use` of data/power.toml, 700 W (four times the shaft pump's 150 W through a motor of about 85 %), drawn only while it had
  water and somewhere to put it at its last look (`pumps_now`); it lifts at its share of power times 4 (`ELECTRIC`): a bucket in 7.5 s
  to 8 blocks, the same fall past that. Made from 2 steel plates, an electric motor, 3 copper pipes and a bucket; its model the pump's
  with a riveted motor box and a cable gland, no shaft ends. Faster, not deeper: one depth rule for both keeps a lake's reach one number.
Replaces: 0402's pump that draws from its own column or one beside it, up to 8 blocks under it (to "No longer holds").

### The pressure tank is a block that holds a block of water on the pipes [0421, 2026-12-09]
- The next line of the power plan's pipes (`docs/plans/power.md` part 2). The `pressure tank` (7 steel plates and a
  pipe) was only an item, a part of the steam tank and the jetpack. It is a block now (434), as the pipe became one
  (0418): the item row is gone, the recipes name it as before, a save's tank items load as the block.
- A tank is a cell of the pipes' network (`engine::pipes`) that holds `TANK` units, a block of water (sixteen pipes'
  worth), standing a block high: under full its head over its floor is its level, over full it stiffens by the
  water's `K` as a pipe does. It joins pipes and tanks on its six faces, each through a pipe's bore, so nothing new
  runs a step: the cost a cell is the pipe's own (the row in `docs/perf-debt.md`).
- So a pump beside a tank or on its line fills it, a boiler beside a tank or on its line drinks from it when the
  pump stops, a tank above the line is a water tower and one below it fills first. A tank dug pours its water out
  where it stood, or books it removed; the save and the ledger count it with the pipes'. Looking at it shows its
  fill and pressure.
- Taste defaults, the developer may change: a block of water a tank; steel for it (no cheaper tank before steel);
  it takes water only, and only from the pipes (no bucket filled at it or emptied into it yet).
- Accepted, from the review: a pipe put in a tank's cell with no dig between (a bot's or a tool's place) keeps the
  tank's units, so it starts far over full and pushes them out at a high head, no unit lost; the block stacks as any
  block and weighs by its row, the item's stack of 4 and density went with its row; the items after it moved one id
  down, as at the pipe's (saves keep names). A boiler beside a tank takes up to its bucket's room in one drink.
- Not yet: steam and pressure kept in it, a valve, a tank inside the steel boiler in place of the bucket (part 4).

### The building items' look pass; the brazier and the sundial taken out [0422, 2026-12-09]
- The developer's calls (2026-12-09): "Make our new blocks look more pretty"; "remove brazier" (out of the game:
  its row, recipe and model); "drop the sundial" (its gnomon cast no shadow on its dial: a placed model's shadow
  rays skip what lies within a few cm of their start, so it could not tell the hour). Their ids, 754 and 776, stay
  unused; a save that holds one keeps an id with no row.
- The look (Claude's taste calls under the standing ones: the Studio's modern look, realistic but exaggerated):
  sawn wood shows grain lines, growth rings and knots, a post's top its end grain; logs have furrowed bark;
  walls are dressed stone in courses; wrought iron rusts lightly low down, copper takes verdigris; every box's
  edges are bevelled; cloth is woven, hemmed with a running stitch and pleated; furniture is walnut with tapering
  legs; the flower pot is terracotta and the chimney red brick. Hardware where a real one has it: nails, rivets,
  straps, hinges, braces, rings. The look lives in `tools/paint_building.py`, which refuses two boxes sharing a
  face (the engine's own test), and the wooden door is drawn there now too.
- A decoration's light paints its flame on its model (candle, sconce, chandelier, fireplace), so it shows in
  hand and in a slot; the slot's own flickering flame is drawn over a torch only (`inventory::flame_in_slot`:
  a flame that is not decor).
- Replaces: 0419's eight lights (now seven) and its sundial.
Open: a sundial needs a placed model's small shadows on itself (the trace's near skip), renderer work.

### Steam in the pipes: counted, cooling to water that must drain [0425, 2026-12-09]
The third line of the power plan's pipes (`docs/plans/power.md` part 2).
- The developer's calls (2026-12-09): **physics only for now**, nothing uses piped steam yet (its users come with the
  steel boiler, part 4, and after); cooling is **mild**: a level line of about 30 blocks works with no care, a longer
  one or one that runs down from the boiler needs a drip leg. On "how would we slope a pipe in a block game": no slope
  is needed, water in a level pipe spreads along it and falls where a pipe goes down, so a drain is a pipe down from
  the line with a pressure tank under it.
- **Steam is water counted finer**: 256 grains a unit (`pipes::GRAIN`), held by a pipe or tank cell beside its water.
  It only ever enters in whole units, so the grains in the pipes stay a multiple of a unit and the world's water
  ledger stays exact. A cell's room for steam is what its water leaves free; its pressure is its grains over that
  room (a pipe's whole bore holds 32 units at 10 bar: steam far denser than real, a taste number).
- **It spreads by pressure, with no state on a link**: each step a cell gives a neighbour an eighth of the grains
  that would level their two pressures (`SPREAD`). No gravity on it, and it does not push the water.
- **It cools**: once a second a cell's steam loses 1/128 to water in that cell (through `dew`, the grains not yet a
  unit); a cell with no room left condenses all of it. Measured in the tests: a level line held at 10 bar at its first
  cell keeps about half of it at 30 blocks (4.3 of 8.6 bar) and none at 90. The share follows the air and lagging since
  0445.
- **A boiler makes it**: once a second a pipe or tank beside a boiler whose fire burns at 100 C or more takes whole
  units up to the boiler's own pressure, at most what the fire boils (91 units a second at 300 kW: a block in about
  45 s at the steel boiler's full fire), out of the boiler's bucket. The condensed water that reaches the cell
  beside the boiler is drunk back (0418's drink), so a level or rising line drains itself into its boiler; a line
  that runs down needs a drip leg (in the test the tank under one caught 2311 of 2341 units condensed). The bucket's
  last unit is never taken: the boiler's own boiling ends the bucket as before. Any pipe with room beside a hot
  boiler takes steam, its feed pipe too.
- A cell dug gives back its water and its steam as whole units, the grains left over kept by the network (`loose`).
  The save keeps steam in its own tail; looking at a pipe or tank shows its steam's pressure and temperature (the
  temperature that pressure boils at: `boiler::heat_of`).
- Not yet: a machine that takes steam; the boiler's heat and shaft paying for the steam it gives; a pipe that bursts
  (0427). A vent or valve, hot water keeping its heat in a pipe, and the air's own temperature and lagging: built by 0445.

### A pipe or tank over its pressure bursts [0427, 2026-12-09]
The last line of the power plan's pipes (`docs/plans/power.md` part 2).
- A copper pipe holds 16 bar and a pressure tank 25 (`pipes::BURST_PIPE`, `BURST_TANK`): the greater of its steam's
  pressure and its water's head (0.098 bar a block). Once a second the one cell furthest over its limit bursts, so
  a line that goes over together goes a pipe a second and its bursts do not sum on who stands beside it.
- Steam squeezed by rising water condenses (0425's cooling, once a second: a cell whose room shrank keeps its
  steam's pressure and the rest turns to water), so a pump topping up a pipe that holds steam, the boiler's feed
  pipe above all, does not burst it. Pressure rises only by what a boiler gives.
- The numbers are taste defaults, set against the boilers: the portable boiler tops at 180 C (10.5 bar) and never
  bursts a pipe; a steel boiler with a safety valve is held at 190 C (13 bar) and never does; one without climbs
  past 200 C (16 bar), where the pipes beside it burst, before it bursts itself at 212 C (20 bar). A tank never
  bursts by a boiler's steam. Water alone bursts a pipe under about 163 blocks of head, or one far over full.
- A burst: the block is left lying as an item, what it held spills where it stood (steam as water, the ledger
  exact), the boiler's bang and steam play (`Event::Burst`), and who stands within 3 m with nothing solid between
  is hurt, a third of a boiler's burst at its middle. The cells beside a burst one keep their steam: the line is
  cut from its boiler there and cools.
- Looking at a pipe or tank that holds steam shows what it holds.
- Two kinds, two constants; a field of the block's row when a third kind of pipe comes.

### A pipe's heat follows its air and lagging; hot water keeps its heat; a safety valve lets steam out [0445, 2026-12-10]
The last open line of the power plan's pipes (`docs/plans/power.md` part 2). Every number here is a default waiting on play.
- **Steam cools by its air**: once a second a cell's steam loses steam x (T - T_air) / (160 x 128) grains (`pipes::DT_REF`), T the
  whole C its pressure boils at (`boiler::heat_of` in integers), at least a grain while it is hotter than its air, none when the air
  is as hot or hotter. At 10 bar (177 C) in 20 C air that is about 0.4 grain a hundred under 0425's 1/128, and the line of 0425
  still keeps about half at 30 blocks (4.41 of 8.53 bar); at -20 C 3.71, at 100 C 6.33. 0427's squeezed steam and "no room left
  condenses all" are unchanged. The air at a cell is `World::block_temp` there (the weather's air on Terra, the warmth of hot
  blocks near from the heat map, the rock's in the ground), asked once a second only of cells that hold steam or water warmer than
  20 C (`COLD`): a line of cold water asks nothing. On a body without air it is its dust's temperature by the sun. shortcut: a pipe in
  vacuum loses as in air at that temperature; radiation only there, when it matters. The live air comes from the weather's job,
  whose landing a running server records by tick (`Ev::Air`, `Weather::tick_with`'s `Land::Told`) and a replay lands on the same
  tick: the pipes read it as the fires, the gas, the snow and the players' felt air already do (`felt_live`, `Weather::here`), in
  the same standing for replays.
- **The lagged pipe** (block 831, an item too): three copper pipes under three plant fibre at the workbench give three. A pipe in
  every other way (same bore, joins the same cells, 16 bar, the same look-at lines) that loses a quarter of a bare pipe's
  (`pipes::LAGGED` = 4): in the test its line keeps 7.27 bar at 30 blocks where a bare one keeps 4.41. A pressure tank loses as a
  bare pipe (shortcut, said in `cool`). Every place that meant "a pipe" asks `pipes::is_pipe` or `is_cell` (a pipe or a tank).
  Its model is the copper pipe's wrapped in woven fibre, its flanges bare (`tools/paint_machines.py`).
- **Hot water keeps its heat**: every cell holds `heat`, the sum over its units of their C (an empty cell 0); every move of water in
  a step carries its share of the source's old heat (taken in turn of what is left, so water that all leaves takes all of it), so no
  heat is made or lost by flowing. Water a pump or `add` puts in is at `pipes::COLD` = 20 C; condensed steam joins as each whole unit
  at its steam's temperature then (20 C at least); water taken out takes its share. Once a second water warmer than its air and 20 C
  cools 1/128 of the way to the warmer of them (`WARM`), a lagged pipe's a quarter of that, at least 1 of heat while a degree or more
  over (1 a unit would be a degree a second, faster than the rule itself under 128 C apart). Water is never colder than 20 C.
  shortcut: the boiler warms water, the air only cools it (hot air does not warm cold water); no freezing in a pipe.
- **A steel boiler fed hot water boils more**: its fire's units at 20 C feed x 2685 / (2015 + 419 x (180 - T) / 100), T its inlets'
  water's temperature (all of them together) capped to 20..180 C (`boiler::boils_fed`): water's real heat to 180 C and the latent heat
  at 10 bar, 2685 kJ/kg from 20 C. 91 at 20 C, 103 at 100, 121 at 180; a minute in the test 5460 units cold, 6180 at 100 C. The portable
  boiler's bucket is not changed (shortcut: it has no temperature).
- The save keeps each cell's water's heat in a tail after the cables' heat (`PIPE_HEAT_BIT`); an older save loads its water at 20 C.
  As with every new tail, an older build cannot read a save that has it. Looking at a pipe or tank that holds water says its
  temperature ("water at 96 C"): `ToClient::Pipes` gains it, whole C as an i16 (0 with no water), protocol `0x7A_0010`.
- **A safety valve on a line**: a `safety valve` face to face with a pipe or tank cell (lagged too) lets out, once a second, the steam
  over its own pressure (`pipes::VALVE_BAR`, `boiler::bar(boiler::VALVE)`, 13.03 bar, under the pipe's 16), every grain of it, so the
  cell is at the valve's pressure after: the grains go to the network's `loose`, and the whole units that makes go to the air's water
  as a steel boiler's unused steam goes, the rest kept in `loose`, so the ledger stays exact; it lets out after the boilers' steam and before the
  second's look for bursts, and the cell is told at the pressure it blew at. It lets out only its own cell: a line already past 16
  bar away from it still bursts there, so it goes on the pipe the steam comes in by. A valve beside a boiler does as before. While a
  pipe on its faces is told over that pressure the valve blows off as the steel boiler's does (its model's `working` state: the `steam blast` effect and
  `steam.valve`), worked out by each client from the pressures it is told: no new message.
- Measured: a step of 10,000 pipes with heat, a debug build, 12.8 ns a pipe with no steam and 20.7 with (0425's row: 13.9 and 24.3),
  and the second's `cool` 2.4 and 26.9 ns a pipe with a fixed air; through the server's own air 10,000 pipes of hot water cost
  23.9 ms a second on the tick thread, over 5 ms, left for an optimisation batch (`docs/perf-debt.md`, the air cached a column).

### Multiblocks are rows of data/multiblocks.toml [0429, 2026-12-09]
Part 3 of `docs/plans/power.md`, the M2 of 0414 built.
- A `[[multiblock]]` row: `name`, `heart` (one letter, one cell, no port), `layers` (bottom first; rows split by spaces, the
  first row the lowest j, letters along +i, as `data/structures/`) and `key`: a letter is `{ placed, formed }` or a port, a list
  of those. Written for turn 0 and turned with the heart, whose twins `<name> 1`, ... are its turns; a piece with twins is set
  as its twin of that turn. Checked at parse: every block exists, every formed block drops its
  placed piece, no formed block in two patterns or placed anywhere, the heart's placed and formed blocks in no other cell, at most 9 an axis.
- `engine::multiblocks` forms and parts any row (`settle`, `of`, `plan`); `engine::boiler` keeps the pressure and the
  burst and asks the pattern for its valve's cell. The steel boiler's row is today's shape exactly; block ids, saves and the
  protocol are unchanged.
- A row with no guide file of its name gets one drawn from its layers (`steel-boiler`): a step a layer, one for its ports,
  one formed. A file of that name wins.
- Holding a placed piece while aiming at an unformed heart or a cell of its pattern, or at a face that places into one, shows what it still wants (0455).
Alternatives rejected: a free-size shell (M3) and one item a structure (M1), in the research note.

### Late machines are multiblocks [0506, 2026-12-17]
The developer's call: the further on in the game, the more machines are multiblocks (rows of `data/multiblocks.toml`,
ADR 0429). Early Electric (wire, meter, motors, machine shop) stays single blocks; from the aluminium smelter on
(steps 7 to 12 of `progression.md`: smelter, big power, cooling tower, clean room, silicon) a new important
machine is a multiblock unless there is a reason not to; in the Space age and after, nearly every important
factory machine is one. Small helpers (a gauge, a meter, a valve, a pipe) stay single blocks.
The silicon step's arc furnace is a multiblock; the chip fab is one block with a 4 x 4 x 4 model (the developer, same day).

### Welding, the machine shop and the great-current multiblocks [0514, 2026-12-17]
Steps 4 and 7 of the Electric age (`progression.md`), the developer's picks.
- **The arc welder** (single block, 5 kW by wire, worked as the chip fab: its share of power is its rate) joins 2 steel plates into a `welded plate`; 4
  make 4 `welded boiler casing`, 7 round a copper pipe a `welded pressure tank`, at a workbench as the riveted ones of boiler plate. A welded seam holds its plate, a riveted one about 70 %: a steel boiler of
  welded casings with no riveted wall bursts at 40 bar (251.5 C, `boiler::BURST_WELDED`), so its unused steam (at most 23 bar) never bursts it,
  but dry it still does; the welded tank holds 60 bar on the pipe line (`pipes::BURST_WELDED`), the riveted one 25. Defaults waiting on play.
- **The machine shop** (single blocks, 3 kW each): the lathe turns a `true shaft` (2 steel ingots) or 4 `ball bearing` (1 and a charcoal to case-harden them), the milling
  machine 2 `cut gear` (a steel plate). A true shaft between two bearings makes 2 `steel shaft`, a shaft part of 0.1 N m friction, a tenth of
  the oak axle's (a rolling bearing loses a fiftieth of a plain one's or less). The crystal puller takes a true shaft, 2 bearings and a cut gear.
- **The aluminium smelter** (ADR 0506: a multiblock, `data/multiblocks.toml`): its interface in the middle of the front of 23 `bus casing`,
  4 deep, 3 wide, 2 high. Alumina and coke in, aluminium out at its interface's window; the electrolyser no longer makes aluminium. 100 kW by
  wire (a real pot draws half a megawatt and more): more than a bus bar's 72 kW and six steam turbines' 90 kW, so it is the first demand that
  needs big power; never lowered to fit a source. Heated by its share toward 1200 C, so short of 80 % it makes nothing.
- **The arc furnace** becomes a multiblock the same way (the developer, ADR 0506 amended): 17 bus casings, 3 by 3 by 2, its old block the
  formed heart, placed as `arc furnace interface`; its recipe, 20 kW and 2400 C kept. An old arc furnace block put down alone, without its walls, turns back into its interface (`multiblocks::settle`), so it never works wall-less.
- **Power port**: every formed wall of both is a wire of 600 mm2 (300 kW) in `data/power.toml`, a pot shell's collector bus, so a cable
  on any wall reaches the heart; no separate port block. As every pair of electric blocks side by side is joined (`power::networks`), a lamp
  or machine against a wall is on the heart's network too, and the walls join the networks that touch them; a cable-only port would need a
  rule of its own in the network build, left until it matters in play. Items go in and out at the interface's window.
- **Their casing** (the cooling loop's waste heat, `server::cooling`): a formed multiblock's casing is all its cells, each a casing's heat
  capacity and air, and water on any outer face of any cell cools it. So the smelter's 50 kW of waste over 24 cells holds some 35 C over
  the air and runs without water; the cooling test's hot machine is now the electrolyser. The arc furnace wants its loop (below).
Alternatives rejected: a welded steel pipe (a third pipe kind and model, no source past 23 bar yet); a cryolite item (no fluorine source in
the ground; the bath is taken as part of the built pot); a precision gearbox (another model; the steel shaft shows the gain).
Open: chutes into a multiblock's other cells; whether turbines built with bearings should lose less; a steel boiler's burst point read
from its walls twice a tick (`docs/perf-debt.md`).

### The arc furnace needs a cooling loop, the smelter is cooled by air [0515, 2026-12-18]
The developer's call, settling 0514's open question: a formed arc furnace has water-cooled wall and roof panels, as a real electric arc
furnace has; the aluminium smelter is air-cooled with no loop, as a real pot is (water is kept away from molten aluminium, its shell is
cooled by air). In `server::cooling` a machine that needs its loop (`needs_loop`, by name: the arc furnace) has one cell's casing capacity
(not its 18) and `LOOP_AIR` (a tenth) of a casing's air, while the water on any outer face of any of its cells cools it if that water's
network holds a radiator or a cooling tower (a bare pipe sheds some 2 kW/K by itself: a dead-end stub would do). Parted, its interface
keeps the casing's heat, cooling in the air, so a wall put back does not cool it. So alone,
its 10 kW of waste takes it past `HOT` in about 2 minutes (its silicon, wanting 95 % of its draw, stops there), to half its draw at 4 and a
tenth at 10, settling just under `CUT`; with a copper pipe of water over its 9 roof cells to three radiators it holds at 24 C at full draw.
Water poured in the world on its faces counts for nothing: only the pipes' water on a face cools a casing (0513). The smelter is unchanged.
Alternatives rejected: a share of every multiblock's cells as casing (the smelter would want a loop too); a latched thermal trip (a new
rule; the casing's speed already falls to nothing at `CUT`).
Open: the arc furnace reaches `HOT` in some 2 minutes because the casing's capacity (`cooling::C_CASE`) sets it; faster wants a smaller
capacity for a loop's panels, kept off while the casing's explicit step must stay stable with water on all 42 faces.

### The steel boiler drinks by pipe and boils by its fire [0430, 2026-12-09]
The first three lines of part 4 of `docs/plans/power.md`.
- The developer's call: its water comes **by pipe**, not by an intake that lifts water itself (the research note's sketch).
- A `boiler intake` (a boiler casing over a copper pipe at the workbench) is a port of the steel boiler's row in the two cells of the
  middle layer across its axle (`"CWC CCC CWC"`, either or both, a casing still fits). Not the bottom layer the plan first named: the
  formed model draws its fire doors on those two cells' outer faces; the cells over them are free but for the drum and a gauge. Formed
  it is the `boiler inlet` (two turns), a tank cell of the pipe network (`TANK` units, the head rule, told, saved and in the ledger as
  any tank's); a pipe on it feeds it. A boiler with no intake forms and stays dry.
- Amended 2026-12-12 (commit 391462c2): a placed `boiler intake` is a tank cell before the boiler forms too, so a pipe can fill it
  while it is being built. A boiler taken apart therefore keeps its water in its intakes; an intake dug pours it out where it stood.
- Once a second a formed boiler whose fire burns at 100 C or more boils `hrr x 91 / 300 kW` units (91 at its 300 kW) out of its inlets
  in their pattern's order, less when they hold less, whatever its shaft asks: pipes on its walls take steam out of that (0425's rule,
  up to its pressure), the rest goes to the air's water (`vapour`, as heat's boiling does). The boiler never gives steam at an inlet's
  face, but joined lines share their steam: a wall pipe joined to the feed line carries steam into the feed pipe and the inlet, where it
  condenses back to water (a return loop; no flag per cell). It is dry when it boiled nothing for want of water. Its shaft's torque is
  multiplied by its share of steam: what it boiled less what its wall's pipes took, over what its fire could boil (`Now::Engine { steam }`,
  0..1; the portable boiler's is 1 or 0). Its fire burns with no work in it, as an open fire does, so a dry boiler over a fire climbs to
  its burst unless its valve holds it.
- Its window shows only its fuel slot, its water (per cent of its inlets' room, or "no intake") and the least of its fire (0 or 1), its
  water (the shaft's share of steam above) and its demand (0402's `4x(1-x)`), named in that order on a tie; the look-at panel the
  same, short. The client is told the water and demand shares (`ToClient::Boilers`, protocol `0x7A_000C`); its fire it already knows.
- Old saves: a boiler formed before has no inlet and is dry; a bucket left in it is an item to take out (its in and out slots show
  while they hold something). A lit one without a safety valve therefore climbs to its burst.
- `dry` is not saved: a reloaded boiler climbs as a wet one for its first second.
- Protocol `0x7A_000C` refuses older recordings and replays.
- The cell picked to burst each second is the worst of those that can burst (copper pipes and pressure tanks): an inlet over its
  pressure never bursts and hides no pipe that does.
- Not yet: the portable boiler's bucket following its fire's heat (power.md's Open); the steam taken costing the boiler heat.

### The steel boiler's generator piece gives 2500 W by wire [0434, 2026-12-09]
The last line of part 4 of `docs/plans/power.md`: the steel boiler's power by wire without a dynamo line beside it.
- A `generator` (a boiler casing, two dynamos and two copper wire at the workbench; taste default) is a piece any outer casing
  of the boiler may be (0452). Formed it is the `boiler generator`, which drops the generator; parted, the
  generator is a piece again and nothing more.
- Formed it is no new kind: a `load` on the boiler's shaft (`data/shafts.toml`) and a `dynamo` of the wires (`data/power.toml`,
  2500 W: the boiler's 3000 W of shaft less a sixth, as the dynamo's 240 W gives 200 W). Like the dynamo, it loads its shaft only
  while its network asks, and cable joins it on any face.
- Its load is sized to the boiler: 3960 N m at 0.75 rad/s, with the boiler's friction and its own (20 + 4, and 1 for a
  shaft outlet) 3985 N m, which holds a full boiler at 0.753 rad/s, its engine's best point, so it runs at full rate and gives 2500 W.
- Its load follows its speed (`follows = true` on its shafts row), as a generator's back-EMF does: below its 0.75 rad/s it takes its
  torque times its rate (nothing standing) and gives 2500 W times its rate squared, so shaft work and wire power keep their 2970 to
  2500 at every speed and nothing is made from nothing. Short of steam it turns slower and gives less, never nothing: half fed about
  1100 W at 0.5 rad/s; two generators on one boiler, both asked, about 1100 W each at 0.5 rad/s. The plain `dynamo` keeps its all
  or nothing load and its numbers (plan part 5 has a dynamo asked for a share).
- A load formed in a multiblock is joined inside that multiblock only (`shaft::networks`), to no shaft beside it (`shaft::linked`).
- The formed block has no turned twin: a load's model turns by the way it is joined (`links::turn`).
- Looking at a generator cell shows its own power line ("Takes 2970 W by shaft, gives up to 2500 W by wire"), not the boiler's steam
  and water.

### Machines share a wall, and every hatch one frame [0477, 2026-12-16]

The developer's words, with pictures of GregTech's machines: "how it can be multiple multiblocks together with a shared wall, how the
hatches look, how u can share textures ... with this id like to see our boiler look reworked too".

- **A wall may be two machines'.** A piece one has formed counts as placed for the next, in cells that are in an outer face of it
  (`Pattern::outer`); a formed piece stays formed while any machine of its stands (`multiblocks::owners`). Boilers stand side by side
  (2 blocks apart) or back to back (4). One straight over another shares nothing: the upper one's interface would be in the layer between. A
  wall's casing dug, or either boiler burst, parts both.
- **What is in the wall serves both**: an inlet feeds both fires (a thin feed is split between them, so neither runs dry beside the other), an outlet or a generator
  joins both shafts into one line. A click on the wall opens the first's window, and a pipe on it takes the steam of whichever has some.
- **The casing is calm**: a lit edge, a frame, a plain plate with rivets two each way from its corners; its ramp a neutral grey, not blue.
- **Every hatch has one frame** (`hatch` in `tools/paint_machines.py`), drawn over the casing's own texture, and an inlay that says
  what it is: the intake the pipes' copper flange, the shaft outlet a bronze bearing with the shaft's end, the generator a copper coil
  round a fan that turns, the safety valve louvres with a dark steel stack on top, its cap lifting as it blows off, the interface its fire's door, a dial and two lamps (red while only placed, green as a
  machine). A machine to come draws its hatches with the same frame on its own casing.
- **This look is the default for every machine** (the developer, seeing it: "have this style be the default from now. rework our machines we
  have now in this vibe too"; the safety valve's copper top with its lever was turned down for the plain steel stack). Every machine of
  `tools/paint_machines.py` is painted with the same `metal`, `wood` and `stone`: pixels of two, a calm middle, a lit edge and a dark foot,
  rivets on the large plates, iron and steel in the casing's greys. Shapes and moving parts are as they were.
- **Painted boxes are drawn in merged quads** (`Bx::merged`): neighbours of one colour on a face are one quad, as a calm painting allows. All models
  together had grown past their share of the GPU's buffer (1 478 320 of 2 097 152); the safety valve's 23 900 pixels are now 874 quads.

### The steam machines are real engines in one look [0543, 2026-12-22]
The developer asked for the steam machinery reworked as a showcase, in the techy look. Every steam model is one family: calm riveted
steel, hatches in ADR 0477's one frame, pipe copper for what carries steam, bronze for what bears or measures, round things as true
many-sided drums. What moves is what would: the portable boiler is an upright engine whose piston, rod, eccentric, governor and flywheel
follow the true slider-crank; it puffs up its chimney twice a turn, only under its own steam. The formed steel boiler gets angle irons
and a tall plain stack (the copper hoops round it went the same day: the developer liked all but them); its casings stay the blocks placed (0450).
Two rules for any machine's model: a part named `glow fire` is drawn, by its own light, only while its fire burns (state `lit` or
`working`); a part named `needle` is a gauge's hand, at rest on nothing, turned three quarters round at 20 bar by the steam's pressure from
the heat the server tells. A welded boiler goes past 20 bar with its hand at the stop. A boiler's firelight no longer dims with its
water's heat. No recipe, power or shape changed.

### Belts run by wire and are laid as a line [0559, 2026-12-22]
The developer's call: belts are laid as easily as Factorio's, still cost power, and look as though they carry their own electrics, so a line
is wired at one place. Replaces 0402's belts turned by a shaft line.
- The conveyor and the sorter are machines of `data/power.toml`, 10 W each (taste default), `does = "carry"`. Machines that touch were one
  network already, so a line needs one cable, and it passes the power on to the machines it touches. They draw always, empty or full.
- Pace by the network's share: 2 m/s from nine tenths, 1 m/s from a fifth, else standing (taste default).
- The place button held with conveyors lays after the aim, in survival and creative alike; a cell is laid once its way on is known, so
  corners come out right. It turns only for an aim two cells off to a side.
- The recipe is 2 iron plates, leather, 2 copper wire and a wooden shaft for 4, since a belt has a motor now (taste default).
- The model: a deep riveted casing to the floor, a motor's and a breaker's case at the sides and one cable end to end.
An existing world's shaft-driven belts stand until a cable or a dynamo reaches them.
Alternatives rejected: a motor block a line needs (one more thing to place, what the developer asked to be rid of); belts that draw only
when loaded (a line's draw would jump about). Open: belts up a slope (underground belts: the belt tunnel, draft, 2026-12-26).

### A funnel joins a chest and a belt (ADR 0613, 2026-12-23)
The developer's call: a chest beside a belt must not empty itself; some hopper or funnel pulls things out or puts them in. All else here is
a taste default.
- What only stores (`belt::stores`: chest, supply, request and storage chest, fridge, silo) gives nothing to a belt and takes nothing off it
  by itself. Machines, sorters, chutes, carts, the bucket elevator, pads and gantries are as they were.
- One item, `funnel`, two blocks: `funnel` (3480 to 3483, out of the chest) and `funnel in` (3484 to 3487, into it); the place button with an
  empty hand turns one into the other. Its turn is the way to the chest. No power. `["PCP", " P "]`, 3 planks and a copper ingot, makes 2.
- It stands on a belt, its back to a chest at its own level or the belt's, or in line between chest and belt. Over a passing belt
  `funnel` fills the lane on its side, and `funnel in` takes what passes and lets go on what does not fit. A belt keeps its full pace.
  Between two holders with no belt it passes 2 items a second, as a chute does.
- Laid by hand it finds the chest and its way itself: out where the belt starts, in where it ends.
- An older save (before version 29) remembers each belt end it had at a store and works it as before; a funnel is stood over it, free, as
  soon as the cell above is empty, so no factory stops. Not carried over: belts at chests aboard a ship in flight when that save was made,
  and robots' plans drawn before; those take a funnel set by hand.
Alternatives rejected: a funnel with a window and a list to pick by (the sorter does that); power (it comes with the first belts).
Replaces: 0556's "what reaches the last belt goes into the holder there" where that holder only stores.

### Belts carry items on two lanes, not loose stacks [0556, 2026-12-22]
The developer's call: the factory part feels like Factorio's, so belts must carry far more and cost less than bodies do. Replaces the
conveyor's load of 8 every 2 seconds (0402) and the sorter's look at bodies that pass it (0485, 0488).
- An item on a belt is a place along it (`belt::Belts`), one each 0.25 m on two lanes: 8 a second on a line at its usual pace, 16 at 2 m/s
  (taste default). A block keeps its own lanes, so digging or turning one touches nothing else.
- A belt run into another's side: a corner where nothing else feeds that one, else the near lane only (Factorio's rule), so two feeders
  bring an assembler two parts and neither starves the other. Head to head stops both.
- What reaches the last belt goes into the holder there or waits on it. Nothing falls off an open end any more; no heaps.
- The sorter holds an item at its middle and decides there: what it picks goes aside or waits. With nothing set it is a splitter, by
  turns, all one way while the other is full (a split is what one line for many machines needs; a block of its own would do no more).
- A belt that ends at an assembler brings only what its recipe still wants, up to four makes' worth of each part there and on the way
  (`Furnace::wants_brought`), so one chest of all the parts feeds it. Past a sorter the line does not know its end, and a mixed one can jam.
- Loose stacks lying on a turning belt go onto its lanes, but not a death's. Walking by picks nothing off a belt; the place button does.
- Clients step the same code and are told only what is put on, taken off or let past, and all within 80 m every two seconds.
  Saves keep the items by cell (a tail of its own; older saves load, their stacks still loose).
Alternatives rejected: one list a run (`networks.md`: cheaper for a full line, but every edit splits or joins lists); a shaft of bigger
stacks (more items a body, still bodies). Open: belts up a slope (underground belts: the belt tunnel, draft, 2026-12-26; faster belts: the fast conveyor, draft, 2026-12-24).

### Assemblers are slow and big parts dear (ADR 0692, 2026-12-25)
The developer, asked whether assemblers should be much slower and big parts cost more: yes to both. One industrial assembler made 69 carrier
rockets a minute, so a factory was nearly all smelters and one assembler was enough for everything.
- An assembler takes 2 s a filled cell (0.5 before): a full grid 18 s. The industrial one stays four times as fast. By hand stays instant.
- A `[[recipe]]` may give its own `seconds`: carrier rocket 240; guidance unit, compute box, satellite bus, luna probe, supply pod and the station's
  capsules and modules 60.
- Dearer: a carrier rocket 3 tank sections (1); a ship engine 2 engine cores, 4 valves and 4 harnesses (1, 2, 2); a cockpit 8 hull panels (4); a batch of
  fuel tanks gives 4 (8); 4 hull panels give 4 ship hull (8); a large ship engine 8 valves and 2 guidance units (4, 1).
- Amounts only, never another kind of thing: a line that stands goes on, slower, with the belts it has.
- The numbers are Claude's. `cargo run -p engine --example pace`: first launch 8.9 to 12.2 h as before, an own ship 13.6 to 19.8 (13.0 to 18.5), Luna 14.2 to
  20.8 (13.6 to 19.4), about the developer's hour 20.
Alternatives rejected: a slower assembler alone (4x is nothing against a rocket a second); dearer engine cores (the first rocket would come hours later).

### The assembler makes grid recipes by itself [0555, 2026-12-22]
The developer's call: the middle of the game scales as Factorio does, assemblers first. One block, 2 kW by wire (taste default), makes
the one grid recipe chosen in its window, two seconds a filled cell at full power (half a second until 2026-12-25: "Assemblers are slow and big
parts dear", above).
- It is a row of `[[furnace]]` with `assembles = true`: slots, chutes, belts, power, saves and window are the driven machines'. Its works
  (`Recipes::assembly`) are made from the grid recipes at load, one for each way of a cell's alternatives (a make takes one wood throughout).
- Every recipe but the 16 that keep a tool: those stay handwork, or the trip hammer's and the sawmill's. A partly used item is refused.
- The choice is `Furnace::choice` (unread since 0323), sent by `ToServer::Choose`; it stays while the machine is empty. Another choice hands
  the player what no longer belongs. A furnace has twelve slots now (three more inputs, last): older saves are padded; the wire's version is raised.
Alternatives rejected: a recipe guessed from what lies in it (a belt's first item would decide); a separate list of assembler recipes
(two to keep in step). Open: faster assemblers, and an assembler that keeps a tool.

### Every machine is in the steam machines' look [0547, 2026-12-22]
The developer asked for every other machine family to get the steam gear's treatment (0543). 69 models were rebuilt, a family at a
time: the shaft workshop, power, pumps and tanks, furnaces and heat, chemistry and electronics, mining and oil, instruments and the
windmill. What holds for a new machine's model:
- Calm riveted steel on feet, darker lids and plinths, bronze for what bears or measures, copper for pipes and windings only (no
  hoops), round things as true many-sided drums. Green enamel is for machine tools and precision gear, white for what is clean or in the wind.
- A front has a dial, lamps and a plate; the back a cable's gland. Fire and lit lamps are in `glow fire`, dark while it stands.
- What moves is what would, and nothing that turns cuts what stands still. A shaft lies on its cell's middle line along its axle.
- A model may stand out of its block, and a formed multiblock's heart may dress the whole (the cooling tower's stack and fan).
Left as they were: the chute, the water wheel and the driven rail (an earlier age's), and the windmill's blades (redrawn 2026-12-26, see 0518). No recipe, power or shape changed.
The developer liked them all but the gearbox and the step gear, open cages of cogs both, so these were drawn anew the same day: the
gearbox a closed casing of six bevel gears, cut away along the six edges where the teeth truly mesh; the step gear a wide drum
at its slow end, its gears in sight, and a narrow one at its fast end, with an arrow and x2 on it.

### Decoration blocks and armour are in the makeover's look [0552, 2026-12-22]
The developer asked to "improve all decoration blocks and armor"; read as their look, no recipe, warmth, protection, shape or
place for an item changed. 74 decoration models and the 12 armour items were drawn anew with the machines' rules (0547). What holds:
- The surfaces are worn and noisy, not calm: the first redraw's plain planks were "cleaner but i miss the darker more noisy
  patterns on some things like fence, barrel, chest" (the developer, 2026-12-22). Wood has streaks of grain, stains and a ragged dark
  foot, walnut is near black, stone and leather are mottled, bricks are small with dark joints, iron is dark with patches and flecks
  of rust. Cloth, brass, glass and lamps stay clean. Cloth is deep red, blue and linen. Round things (barrel, stool, side table, pots, candle dish) are many-sided drums.
- A wooden door's top half has a model of its own, with panes; it no longer repeats the bottom's knob.
- A part named `glow` is always drawn by its own light (a lantern's panes, a sconce's flame, a hearth's embers); `glow fire`
  stays the one that is dark while its machine stands.
- Worn metal armour is plates, not a skin: cheek and neck guards, a comb, two breast plates over lames, forearm plates, knee
  cops, lamed toes, all sized from the look's own parts. Copper is the lighter set, iron has a nasal and a lame at the hips,
  steel is told from iron by brass edges and a red plume.
- No two plates of a dressed look share a plane as it stands, across its parts too, not only within one.
64 decoration blocks of 16 kinds in view cost no more than before (`models` pass p50 0.97 and 0.99 ms old, 0.88 and 0.88 new; `table` within
the runs' spread), so there is no debt row; armour worn by many players at once was not measured.

### Every hand tool is redrawn, each metal with a shape of its own [0558, 2026-12-22]
The developer asked to "get started on making tools look better", with the decoration blocks' look (0552) as the vision. Read as the
look only: no recipe, reach, speed or wear changed. 64 models: the 29 hafted tools, the loose heads, saw, wrench, fire tools,
telescope, electric tools and the pails. What holds:
- A tool's metal is told by its shape, not only its colour. Flint is knapped and lashed with cord; copper and bronze are plain
  castings on oak; iron is forged on walnut, with a poll on the axe, a peen on the hammer and an adze on the pick; steel has brass
  fittings and a double-bitted axe.
- Metal is mottled and flecked (verdigris, rust), hafts are grained and wrapped; only the ground edge is clean and bright.
- A loose head is the tool's own head, with the eye open for the haft.
- The electric tools have the machines' riveted casing, brass bands and leather grips.
- A worn tool's angled points shorten along their own length; what lies on the haft's line never
  shortens, nor does a hoe or an electric tool.
- A pail's water is several boxes on one middle, so they lean as one surface.

### A multiblock's pieces stay the blocks that were placed [0450, 2026-12-12]
The developer's report (2026-12-11): multiblocks should stay real blocks, as GregTech's do; the formed steel boiler was one
drum of a model over its 27 cells. Now every formed piece looks like the block that was placed there:
- `boiler wall` is a cube painted as the `boiler casing`; the fittings (valve, intakes, outlets, generator) are the casing
  with their fitting on it, formed as placed. The heart's model adds only what shows that it runs: a short chimney, with its fire, smoke and sound.
- A cube with no model that is asked into a state plays the states of the model of its own name (`models.rs`): the top casing
  of a boiler with no safety valve still whistles.
Alternatives rejected: forming nothing but the heart (the pieces would no longer say what they belong to, and old boilers
would come apart).

### Every multiblock has an interface block of its own, and shows what it still wants [0455, 2026-12-12]
The developer (2026-12-12): each multiblock has its own interface block, so the hatches, outlets and casings can be shared by many
machines; held or placed it shows what to build, and a right click on it opens the machine. The ghost shows the blocks to place solid,
and those placed green or red by whether they can be right.
- A machine's heart is its interface, the block `<name> interface`, checked when `data/multiblocks.toml` is read. It stands in an outer
  face, front to the player who places it, and turns four ways; every other piece may be any machine's. The steel boiler's is the middle
  of its front's bottom row, so it goes down first, on the ground: `steel boiler interface`, which was the `steel firebox`. The machine's
  fire, window and engine are in its cell.
- **The plan** (`multiblocks::plan`, `site`): every empty cell holds the block it wants, seen through (solid until 2026-12-23, when the
  developer asked for "more see through"; `GHOST_A`, 40 %), 0.8 of its size, in a blue outline; a
  block that fits is outlined green, anything else red, the ground too. It shows for an interface in hand where a click would put it,
  for a placed one looked at, and with one of its pieces in hand within 16 m of it.
- The place button on an interface still to build opens its guide, with no block in hand; on a formed one, its window, whatever is in hand. The other cells
  open the window with no block in hand, else take the block. The look-at panel counts what is still wanted.
- The boiler's shaft comes out at its shaft outlets only (0452's two free ends are gone, and with them `boiler axle`): nothing
  joins it that is not a part.
- A load that follows its speed is taken at the step's end (`shaft::step`), so any number of generators share one boiler's 3000 W.
- A pipe or a cable in a slot, a hand or a pile is a straight length, not its bare joint.
- A boiler bursts, and fills a steam tank, from its middle cell (`multiblocks::middle`), not from its interface.
Breaks: a steel boiler built before this comes apart at load: its firebox is an interface in the middle and two casings (its axle's ends)
are gone. Alternatives rejected: an interface beside the firebox, which
would give a machine two blocks that stand for it.
Open: a second machine needs its own formed twins of the shared parts in `data/blocks.toml` (a formed block names its machine).

### Any outer casing of the steel boiler may be any part [0452, 2026-12-12]
The developer (2026-12-11): a multiblock is built of casings, and any of them swaps for an intake, an outlet and so on; modular, as
long as the pieces and the form are right. And (2026-12-12): no duplicate items, a real model or texture on everything.
- The steel boiler's 25 outer casings each take a casing, `safety valve`, `boiler intake`, `shaft outlet` or `generator`, any number
  of each (`data/multiblocks.toml`, letter C). The casing shut in at its core stays a casing. No part is required.
- **`shaft outlet`** (a boiler casing and a wooden shaft; formed `boiler outlet`): an end of the boiler's shaft, on every
  open face.
- A shaft part formed in a multiblock is joined to its heart wherever it stands, at the heart's speed (`shaft::networks`).
- The valve that blows is the highest one held; with none, the top middle casing whistles.
- A part shows its fitting on every face, so it has no way to lie. Known look: one in a fire door's cell or under the chimney
  stands through it.
- **The lists hold each thing once**: `Items::shown`, what the tabs hold, is what every search and the recipe viewer list. A block
  that drops another is a state of it and never shown; `hidden` in `data/items.toml` names the rest (a crop's stages, the bare cut
  shape). Nothing was deleted: saves, `/give` and `/place` know them all.
- **Everything listed has a model or a painting** (a test): the last 27 blocks and 22 items drawn by the shader's pattern or as
  another block's cube were painted. Glass (clear) and fire (moving) are the shader's on purpose.
Alternatives rejected: a part that shows only on the face it was placed by (six twins of each block, for the same machine).
Open, the developer's taste: how the new paintings and models look; whether the boiler should need at least one intake to form.

### The steel boiler's parts and the wires, made to read [2026-12-12]
The developer: "Improve texture and model look for the special parts going in multiblocks and also the wires. Wires and
pipes look too much alike, make pipes chunkier and bigger as well."
- **Casing**: `boiler casing` is repainted a darker steel (the palette ramp follows), one plate a face with a seam
  across the middle and rivets at its corners and seam; the formed wall is the same cube.
- **Pipes**: `copper pipe` arms grow from 6 to 12 px, its joint from 8 to 14, and the flange's 8 px ring becomes a
  14 px coupling; `lagged pipe` from 10 to 14 px arms, an 18 px joint and a 16 px coupling in its fibre sleeve. The
  arm faces are painted dark at the edges and bright down the middle, so a square box reads round at 32 px a metre.
- **Cables**: a flat cloth strap (6 x 4 px thin, 10 x 6 px thick) with a copper splice and a terminal lug, no longer a
  square tube, so a wire and a pipe read apart by silhouette; the bus bar stays the flat bare copper bar.
- **Parts**: the safety valve a bigger bronze seat, dome and spindle, a weighted lever with a red weight, and dark
  vents with bronze frames; the intake a 20 px bolted copper flange with a dark bore on every face; the shaft outlet
  an 18 px bronze bearing with a dark ring; the generator a 24 px copper coil round an iron hub on a 20 px slotted
  housing; the interface a red valve wheel and a door handle and hinge.
- **Cost**: 37k quads more over the fourteen models (a pixel-quad count of the box faces), 1.34M of `MAX_MQUADS` 2.1M in
  the quick stand run; no new model, state, pipeline or shader. Looked at in the Studio's 3/4 sheet and a placed line at
  the spawn (`out/parts-after9.png`, `out/parts-final2-frame.png`).

### Clear pipe segments and the copper wrench [2026-12-13, redrawn 2026-12-14]
The developer: pipes like Create's, chunky and joined end to end and splitting; a wrench makes one segment clear and
the actual liquid moving in it is seen. Only the default pipe is an item; the clear look is a state of a placed segment.
- **The shape** (2026-12-14, after Create's own picture; it replaces the striped tubes of 2026-12-13): a 20 px tube with a
  24 px flange 4 px thick at both ends of every block, painted in pixels of two (the blocks' grain) in `pipe copper`. A pipe
  joined along one axis is a straight `run x|y|z`; one that turns or crosses is a `hub` plate with a flanged arm a joined
  side; one with a single neighbour runs on straight to an open flange with a dark bore, one alone lies along x
  (`models::run_on`, `RUN`). Drawn by `paint_machines.copper_pipe` and `clear_pipe`.
- **`clear copper pipe`** (block 838) is the same pipe cell in the network (`pipes::is_pipe`, `is_cell`, `links`), drops a
  copper pipe, and no recipe or guide names it. Its tube's sides are planes cut open in a pale frame, so one sees in and through.
- **What it shows is the simulation's**: `ToClient::Pipes` also carries a clear pipe's flow along the grid's axes (what passed
  its faces that second, `Pipes::flow`, sixteenths of a m/s; protocol 0x7A_0013). The client slides 12 slices of water along the
  bore at that speed, as high as the pipe is full, steam (white) in the rest, none drawn over 90 % full (`models::bore`).
  Water that stands still is drawn still.
- **Wrench**: `copper wrench`, two copper ingots over a stick at a workbench. The place button with it sends
  `ToServer::Wrench(cell)`; the server checks alive, a wrench in hand, reach and a copper or clear pipe there, turns that one
  cell and keeps its units. A lagged pipe is left alone.
- **Steam squeezed by water** (amends 0427): a click burst a pipe of a feed line beside a boiler. The room steam had is now the
  most since the last `cool`, kept when the network is built again, and the water the steam condenses to counts as taking room.
- **Checks**: `cargo test -p engine pipes::`, `-p server pipe`, `-p client pipe`.

### Pipes and cables: a band, a gauge, end terminals and worn casings [2026-12-12]
The developer picked the next pass from the review list: the pipe's segmented look, the missing working states, the
parts that read as plates, the repeated casing and the cable's clamp chain.
- **Pipes**: the coupling is a 12 px dark band at the arm's own diameter (14 px lagged), not a plate; a small bronze
  pressure gauge on the joint (a dark face, not a white bead) shows the line's `filled` or `steam` state, set from
  `ToClient::Pipes` in `frame/messages.rs` (a low ice light, or a steam wisp and a white light). It shows that a pipe carries
  something, not a level; end caps, elbows and brackets still need a run direction the model is not told.
- **Cables**: a cable is one cloth strap through the cell, with no splice or clamp between blocks. A copper terminal
  is drawn only at an open run's end: a new `end` link part, shown when that side is open, its opposite is joined and
  only one side is joined, so a long line has copper only at its two ends (and a T or a corner has none). A cable
  ending at a machine still has no terminal on the machine's side; that needs a neighbour-kind link rule (the model's
  `link` parts know joined or not, not what joined).
- **Parts**: the generator has a terminal on each side (±x/±y) and a cross fan on each end (±z) with a `working` clip;
  the shaft's end has a dark keyway; the safety valve's lever and red weight are a part that lifts on its `working`
  state; `boiler casing` has three variants (clean, sooty foot, worn scratch), the model's parts using the clean one.
- **Checks**: `models::tests::no_two_boxes_share_a_face` passes (it caught the fan/terminal and band overlaps),
  `models::tests::a_cable_terminal_shows_only_at_an_open_end` passes, `cargo check -p client` passes,
  `technoape-studio check=1` ok. Still open: a real fill level, cable heat glow and machine-side terminals. The new
  end rule is tested, but the rebuilt client's `stand` `at=`/`place=` did not take while another session's UI changes
  sat uncommitted, so a placed line is not yet read with it; refresh `build/` and look.

### Cable runs as a graph: a flow a run, copper's loss, a dynamo asked for a share, the stores' charge saved [0438, 2026-12-10]
Line 2 of part 5 of `docs/plans/power.md` (research E3, `networks.md` "Wires"; solver from `prototypes/wire-rings`).
- A `wire` row of `data/power.toml` has `copper` (mm2) and `carries` (W); `copper cable` is 1.5 mm2 and 3600 W. Its ohm a metre is
  copper's 1.72e-8 ohm m over its area. One voltage, 240 V (`power::VOLTS`), never shown.
- Each network keeps a graph (`power::Graph`) beside its cells, built when the networks are (still all of them after any edit to a
  machine). Machines that touch face to face are one node; a cable cell with exactly two neighbours in the network is in a run, any
  other cable cell (a dead end, a junction) is a node. A run is one edge: 1 m a cell, plus half a metre for each end that is a cable
  node (a machine end gives none); two node cells side by side, one a cable, are an edge of their halves. Its limit is the least of its
  cells' `carries`. A run from a node back to itself, or a loop of cable with no node, carries nothing.
- A spanning tree, breadth first from the node of the network's first cell (in key order) that is a node, the edges in a fixed order
  (cells, then the six sides); every other edge closes a ring, and the first 64 rings (`power::RINGS`) are solved by the ring matrix
  and its Cholesky factor, set up once a graph; a ring's edge past them carries nothing (its setup grows with the rings cubed).
- A run loses (min(|flow|, limit) / 240)^2 times its ohm, W: capped at its limit on purpose, since far past it one fixed voltage books
  more loss than the supply (overheating is a later line). 100 m of thin cable at 3 kW loses 179 W.
- Each sub-step: the pool as before, without the loss, on a copy of the stores, gives each node's power (sources at the share not
  spilled, machines at the share served, each store what it took or gave); one solve gives the runs' flows and their loss; the pool
  then serves that loss as a demand beside the machines' want, at its one share. The ledger: made + drawn = used + lost + charged +
  spilled (`Ledger::lost`). `Server::cable_flow(b)` reads a run cell's flow, limit and loss from the last step.
- A dynamo is asked for a share of its power, 0 to 1, every dynamo of a network alike: the machines' want, the runs' loss and what its
  stores can still take at their rate in a second, less what its panels make, over what its dynamos give at their shafts' rate now
  (at a standing shaft, all of it), and 2 % more (taste default: the shafts answer a step late and slow as they take the load; what
  is over charges a store or is spilled). It is worked out after the step, from the loss just solved and the stores as the step left
  them, and is what they give the next step. Its shaft load is its torque times that share (`shaft::Now::Load { share }`; the boiler's
  generator still follows its speed), and past its full rate every dynamo, the plain one and the generator alike, takes only the
  power it gives (its torque times speed over the shaft's), so its shaft's work stays 6/5 of what it makes. It makes its watts times the share times its rate (the generator by its rate squared).
  A steel boiler's generator with five lamps (300 W) gives 306 W for 364 W of shaft work at 1.45 rad/s; asked for all of it, still
  2500 W, but at 0.79 rad/s rather than 0434's 0.753 (past its full rate its torque falls); a dynamo with one lamp 61 W for 73 W.
- The stores' charge is saved: a tail after the pipes' steam with `CHARGE_BIT` (1 << 25) in the rigid bodies' `next`, J by cell,
  written only when a store holds any, restored after the edits are noted. A save without it loads as before, every store empty; a
  charge in a cell that is no store on loading, or past its capacity, is dropped. A restored charge is no flow: the ledger books
  none of it and counts from the load.
- `cable_flow` reads None until a network built again has been stepped once. A run's flow is what the machines beyond it take,
  without its own loss; short of supply the ledger books the loss at the pool's share, while the full loss is the next step's demand.
- Consequences accepted: a share is a step late after a split or a join, and the first real second after a time warp is asked from
  the warp's share; while a shaft speeds up, a dynamo's wire joules may run ahead of its shaft's work within a second (the spin repays
  it; summed over a run the wire never gets more than the shaft gives).
Alternatives rejected: the share asked over the dynamos' full rate (a shaft slower than its full rate would then never give what is
asked, and a lamp behind it would stay dark); two solves a sub-step to serve the loss of the served flows exactly (the loss is small
beside the flow).
Replaces: 0365's "the stores' charge is not saved" and "no wire losses"; 0402's and 0434's dynamo loading its shaft all or nothing.
Open: dimming lamps and every machine slowing alike, thick cable and the bus bar, overheating, the look-at reading (part 5, lines 3 to 6).

### Thick cable and the bus bar: two more wires, 16 and 150 mm2 [0439, 2026-12-10]
Line 3 of part 5 of `docs/plans/power.md`; content on 0438's wire rows, no new rule.
- `thick cable` (block 828): 16 mm2, 18000 W (real copper's about 75 A at the one 240 V). 100 m at 3 kW loses about 17 W (0.6 %), against
  179 W in the thin cable. Black cloth like the thin cable, a 10 x 6 px flat strap, a bigger copper clamp.
- `bus bar` (block 829): 150 mm2 of bare copper, 72000 W (about 300 A). 100 m at 3 kW loses about 1.8 W. A flat bar, arms 12 by 4 px lying
  flat, a bolted plate in the middle, no cloth. Both join every electric machine and any wire, as the thin cable does (`links::linked`).
- A run of mixed cells is one edge: its limit the least of its cells', its resistance the sum of theirs (0438), so one thin cell in a
  thick line still limits it to 3600 W.
- Recipes (taste defaults, waiting on play): 2 x 2 of `copper cable` gives 1 thick cable; 3 x 3 of `copper plate` gives 2 bus bars (bare
  copper, no rubber). Their weights come from the recipes, as the thin cable's does. The looks are a first paint, also waiting on play.
Alternatives rejected: a new rule for a thick cable's joining (it needs none); rubber in the bus bar (it is bare on purpose).
Replaces: nothing.
Open: the journal and guide lines for the two blocks, the look-at reading, overheating (part 5, lines 4 to 6).

### A cable over its limit heats, smokes, melts and sets fire beside it [0440, 2026-12-10]
Line 4 of part 5 of `docs/plans/power.md`, on 0438's runs.
- Each edge of the graph has a weak cell (`Edge::weak`, set by `Graph::new`): the first cable cell, in the order end a's cable node,
  the run's cells, end b's cable node, whose `carries` is the edge's limit, so a junction or a dead end that limits an edge, and an
  edge of node cells only, heat too. None only for an edge with no cable cell, which has no limit. The heat, 0 to 1, is kept by the
  server between steps and across the networks' rebuild, by that cell; several edges can share one (a junction's arms): its x is
  the worst of theirs, and it heats once a second and melts once. A heat whose cell is no longer any edge's weak cell is dropped.
- Once a real second (a time warp does not hurry it: the step's real share, as the dynamos' work), with x = |flow| / limit from the
  step's last solve: over 1 the heat rises by (x^2 - 1) / 10 s a second; at or under 1 it falls by 1 / 10 s a second, to 0 and is
  then forgotten. 10 % over melts in about 48 s, half over in 8 s, twice in 3.3 s; a thin cable at 1.67 times smokes 3 s in and
  melts 6 s in.
- From heat 0.5 it smokes: an event each second at the weak cell (`Event::Cable { at, melted: false }`, the wire's last kind), which
  the client plays as the `smoke` effect. While it smokes, the cells beside the weak cell that can catch and have air (as lava's) are
  heated each second through the fires at 1.0 times its heat (`fire::CABLE`; lava's 10): a log (`catches` 0.05) has a chance of
  2.5 to 5 % a second at heat 0.5 to 1, 20 to 40 s on average, in `burn` beside the lava's and the campfires', a second after the
  power step that found it; a cell dug or melted since lights nothing.
- At heat 1 it melts: the weak cell is air as an edit of that tick, the block left lying as its item (taste default: a cheap fuse,
  the cable is laid again), its heat forgotten, the event sent with `melted` so the client plays `sparks` too. The networks are
  built again, so the machines past it lose their power.
- The numbers (10 s to heat, 10 s to cool, from half hot to smoke, 1.0 for fire) are taste defaults waiting on play.
- Shortcuts: a cable's heat is its own number, not the world's heat map (0436); only an edge's weak cell smokes and melts; a
  heat is not saved, so a load finds every cable cool.
- Consequences accepted: a heat is dropped when its cell stops being an edge's weak cell, so building beside a hot run can cool a
  stretch of it; a body that unloads cools its cables.
- Not done: no sound, no look-at reading of a cable's heat.
- The wire's version goes up (`PROTOCOL`), as the events' kinds grow.
Alternatives rejected: a melted cable gone with no item (a fuse that costs copper every time was harsher than needed); every cell of
a run heating (one number a run is what the flow gives).
Replaces: 0438's "overheating is a later line" for a run past its limit (the loss is still capped at the limit).
Open: the look-at reading (part 5, line 6), a sound for the smoke and the melt.

### A melted cable is destroyed, its heat is saved, and it sizzles and snaps [0441, 2026-12-10]
The developer's calls of 2026-12-10 on 0440.
- A cable that melts is destroyed: its weak cell is air and nothing is left lying. A block in the world is in no ledger of
  the items (one placed was booked out of them then), so nothing is booked, as for a block a fire burns away.
- The save keeps the cables' heat: a tail after the stores' charge with `CABLE_HEAT_BIT` (1 << 24) in the rigid bodies'
  `next`, heat by weak cell, written only when a cable is hot, restored after the edits are noted. A heat whose cell is no
  cable on loading is dropped; a save without the tail loads with every cable cool. The load's first step only sets the
  clock and drops no heat, so a restored heat waits for the networks to be built and stepped: a half-hot cable saved
  melts after as many heated steps as it would have without the save. A saved heat of a cable on a body that is not
  loaded at the first step after the load is lost, as a body that unloads cools its cables (0440).
- Two sounds in `data/sounds.toml`, made from layers (`cable.sizzle` a recording since 2026-12-22): `cable.sizzle`, a short quiet electric crackle over a
  100 Hz buzz, with each smoke event at the cell; `cable.melt`, a sharp snap with a short fizz, as it melts. Taste
  defaults, not heard by their maker; waiting on play.
Alternatives rejected: the melted cable left lying as a cheap fuse (0440's).
Replaces: 0440's melted cable left lying as its item, its "a heat is not saved" and its "no sound".

### Short supply: every machine slows alike and lamps dim [0442, 2026-12-10]
Line 5 of part 5 of `docs/plans/power.md`, on 0438's one share a network.
- A `use` row's `lit` is a list of blocks from dimmest to full: the lamp's is `["electric lamp dim", "electric lamp lit"]`. A
  list of one block reads (that block from `FULL`, dark under it); the old single name does not (no row has one).
- By the network's share: under `DARK` = 0.2 the lamp is dark; from `FULL` = 0.97 its last block; between them the dim
  blocks share the span evenly (with the one dim block: dim from 0.2 to 0.97). A lamp keeps its block until the share is
  more than `HOLD` = 0.02 past the border on the far side, so a share that hovers at a border changes nothing: inside a
  hold band a lamp shows what it showed before. With the one dim block the borders are, both ways: dark to dim from 0.22,
  dim to lit from 0.99, lit to dim under 0.95, dim to dark under 0.18. (`FULL` is 0.97, not 0.98, the review: a dim lamp
  then lit again only at a share of exactly 1, so a network steady at 0.99 showed dim and lit lamps mixed by their
  history.) The three numbers are taste defaults waiting on play; one dim level, more are rows of the data.
- `electric lamp dim` (block 830): half the lit lamp's light, drops the lamp, its model the lit one's with a fainter
  glow (`lamp glow dim`). It is the lamp's machine as the lit block is (`Machines::of`).
- A lamp draws as before: the network's `used` is its share of the want, dim or not. Every machine with works on the
  network runs at that same share (as since 0402); a test holds it for two vacuum pumps and the lamps beside them.
Alternatives rejected: lamps lit only at their full power (0365's); a lamp's light following the share
smoothly (a block a level keeps the light data as it is).
Replaces: 0365's lamp lit only at its full power.

### A cable looked at reads its flow, its limit and its loss [0443, 2026-12-10]
Line 6 of part 5 of `docs/plans/power.md`, on 0438's flows and 0440's heat.
- Asked for, not told to all (the design's "a client receives only the gauges it subscribes to"): `ToServer::Look(Option<Block>)`
  is the cable cell a client looks at, sent as it changes (onto a cable cell, another one, off cable). The server keeps any look
  whose cell is in the world, from any distance; the same look again changes nothing. After each power step, and once at once
  when a new look is set, it sends that client `ToClient::Cable { at, flow, limit, loss, heat }` (W, heat in percent, rounded
  up so any heat reads at least 1) when the reading differs from the last it sent it, and only while the cell is within
  `net::REACH` (16 m) of the feet, checked at each send: the client aims a block up to 8 m from the eye (`AIM_REACH`), so
  whatever the panel names can be read; out of range nothing is sent and the look is kept, back in range a changed reading
  goes again. A dead player and a spectator are read to as well (harmless: a reading is no action). A cell that is no cable
  now, or has no reading (before its network's first solve, while it is built again), sends nothing and the look is kept; a
  client that leaves takes its look with it. Both last in their enums; `PROTOCOL` 0x7A_000F.
- What a cell reads (`Server::cable_flow`): a run cell its run; a cable cell that is a node (a junction, a dead end, one beside a
  machine) the edge at it with the greatest flow over its limit, a node with no edge 0 W at its own limit; with the heat of that
  edge's weak cell (0 cool). A mixed run's limit is its thinnest cell's.
- The look-at line: `Carries up to 3600 W by wire, ` with no reading for the cell (its own limit), else `Carries 2100 of 3600 W
  by wire, loses 84 W, `, then `warming, ` when hot and `smoking, ` from 50 %. Whole watts. The client keeps a reading only for
  the cell it looks at now (a late one for a cell it left is dropped) and forgets it when its look leaves that cell. A bot's
  `look dx dy dz` sends the look too and clears its last reading; its `report` carries the last reading as `cable`.
Alternatives rejected: every reading to every client once a second (a cost for each cable nobody looks at); the reading worked
out on the client (it has no flows).

### The prospecting drill, and coke and boiler plate as steps to steel [0475, 2026-12-16]
The developer's calls; built as ADR 0478 says. A miner that brings rock up comes later in the game; the Steam Age's
drill finds ore, it does not mine it.
- **The prospecting drill** is the steam digger remade: 2 x 2, standing on stone only, on a shaft. It bores 64 blocks
  down and takes nothing out: the 2 x 2 column under it turns to cracked stone, which stays (a mark of the survey, and
  quicker to dig by hand). A hole wears out one steel drill bit, a new item; the rig is picked up and moved.
- **Its finding**: every ore body within 16 m of the hole (ore, richness, depth) and the column's rock layers from
  top to bottom. A button in the machine's screen saves the finding.
- **On the map** a saved finding is a blotch in its ore's colour, as the rock colours are, shared by everyone on the
  server with the finder's name. Hovering it reads the details. The map filters by ore, and a blotch can be marked
  mined out, which dims it.
- **Boiler plate**: rivets (iron, at the trip hammer) and plates make it; the steel boiler and the pressure tank need it.
- **Coke**: coal baked in a closed oven; steel needs it, so charcoal alone no longer makes steel.
Alternatives rejected: only the hole's own column read, or the nearest body of each ore however far (too many holes,
or no search); a firebox of its own or the worn steam tank as its power; a hole that costs only time; findings kept
by each player alone.
Replaces (built, 0478): 0402's steam digger (a 3 x 3 hole, 64 deep, rubble into a chest beside it), and charcoal as the
blast furnace's fuel for steel (0399).
Open: coal becomes a must-find before steel, to be held against "nothing near the spawn but copper"; the recipes, the
drill's time and the bit's cost (taste defaults, tuned by playing); a bronze bearing and a pressure valve with a
gauge as the optional items; when it is built, given ADR 0463 (speed and stability before content).

### The prospecting drill and the steps to steel, as built [0478, 2026-12-17]
0475 built, with these defaults (taste, tuned by playing):
- **The drill** (block 399, the old digger's id and recipe, `was = ["steam digger"]`) stays one solid block; its 4.5 m oak derrick is
  drawn over its 2 x 2 (its cell, +i and +j), whose other three cells are not solid, as the digger's 3 x 3 was. Put down anywhere,
  it stands idle and its page says why until all four cells under it are bare rock; nothing is refused at placing.
- A steel bit (3 steel ingots, `["I I", " I "]`) is fitted by using it on the drill. A layer of four cells takes 3 s at the shaft's
  full rate (a hole in some 3 minutes, a load like the digger's). Rock (anything with a rubble twin) turns to `cracked stone`
  (block 839: digs in a third of stone's time into stone rubble); ore, soil, caves and what was built are left. Something built in
  the column (a window, a model, a multiblock) stops it until it is gone. Taken up before the first layer, the bit comes back; after
  it, the bit is gone.
- **The finding** (`engine::survey`): every ore body with blocks left whose nearest point to the hole is within 16 m, with its depth
  under the drill, how far beside the hole and its blocks left to one figure ("about 300 blocks" is its richness); the rock read
  from the world as generated, top down, in beds. The drill's page (the place button on it) shows it and "Save to the map"; the
  page is read when opened, not live.
- **The map**: a saved finding is a blotch of 21 cells in its ores' block colours on a dark edge, the hole's 16 m across or 16
  pixels, faint once marked mined out, grey for a hole that met no ore. The pointer over it reads the finder, the ores and the rock.
  The ores found on the shown body are buttons under the mode tabs: one pressed shows only the holes that met it, pressed again all.
  A click picks a blotch and offers "Mined out" (or "Not mined out"), which anyone may press. The findings and the holes under way
  are kept beside the save in `<save>.survey` and go with it when the world is removed; every player gets all on joining.
- **Coke**: one coal lump baked 10 s at 1000 C (the bloomery: no new oven) gives one coke. Its fire is 1515 C; the blast furnace's
  bellows now add 80 C, not 300, so charcoal (1450 + 80) falls short of steel's 1540 C and coke (1515 + 80) reaches it.
- **Boiler plate**: the trip hammer beats one iron plate into 8 iron rivets; 4 rivets and 2 steel plates make 2 boiler plate, which
  the boiler casing, the steel boiler interface and the pressure tank now take in place of plain steel plate.
Not built: the bronze bearing and the pressure valve with a gauge (optional in 0475). Shortcut: holes and findings are not in
a server's recording, so a replay begun on a save with a hole under way runs without it.
Replaces: 0402's steam digger (rod and bit drawn down its hole, rubble into a chest); charcoal for steel (0399); the bellows' 300 C.

### Iron and steel armour [0480, 2026-12-17]
The developer's call ("make the iron and steel armour sets too"); the plan's line asked for bronze's too, which is left out: it would
sit between copper's and iron's with nothing of its own. Defaults (taste):
- Four pieces each, `iron`/`steel` `helmet`, `chestplate`, `leggings`, `boots`, made as copper's: the same grids at a workbench, the
  metal's plates on the leather piece. Worn in the same slots (0479), as little warmth as copper's (0.5, 1, 0.5, 0.5 C).
- Kept off a bite or a falling rock: iron 9, 18, 11 and 7 % (the set 45 %), steel 11, 22, 14 and 8 % (55 %); copper's set is 33 %.
- Seen worn as copper's plates are, in wrought iron's dark grey and steel's light one; their item models are copper's in the metal.
Not built: a journal entry of their own (copper's stands for armour).

### Electric heat and the electric motor [0484, 2026-12-17]
The Electric age's first two lines (docs/plans/electric-age.md), on the furnace and shaft code as it is. Defaults (taste):
- A `[[furnace]]` row with `powered = true` has no fire: no fuel slot, no spark, no air. Its heat heads for `air + (top - air) x
  share` at its `rise` and `fall`, the share its network gives it (data/power.toml `use`), drawn only while it has work, so it cools
  to the air's with none. The window shows it as a driven machine's (no fuel slot). The `electric furnace` (block 870): to 1500 C,
  so the bloomery's works run in it by heat, but not steel (1540 C), whose carbon is the blast furnace's coke; 3000 W; `["PWP", "WBW", "PPP"]` (5 steel plates, 3 copper wire, a bloomery for its lining).
- The `electric motor` (block 871): a `use` of 1000 W, drawn only while its shaft line has work (a load at work, a belt or a
  rail), and an `engine` of data/shafts.toml whose
  steam is its share: 2400 N m standing to nothing at 1.5 rad/s, 900 W of shaft at 0.75 rad/s (a crusher, the bellows and a
  conveyor at full rate together). `["IWI", "WSW", "IWI"]` (4 iron plates, 4 copper wire, a wooden shaft).
- `electric = true` (the electrolyser's fuel standing for its electricity, 0366 amended) keeps its meaning; `powered` is apart.
Alternatives rejected: steel in it on coke in its second input (a second steel work for powered furnaces only, more code).
Open: models for both (part C).
### The mining drill [0486, 2026-12-18]
The Electric age's last code line (docs/plans/electric-age.md A). Defaults (taste):
- The `mining drill` (block 879, its `turns` 880 to 882, 0419) faces the look it is placed along, its head away (its model turned a
  half in its file, the head having been drawn toward -z). It stays where it is put and digs a fixed line ahead of its head, 16 cells
  at most: the next cell is the first along the line that is not open, so it passes through its own hole and a cave
  and needs no memory (a save, a hole dug by hand). It stops (and draws nothing) at a liquid, anything built (the prospecting drill's
  rule, 0475: a model, a window, a two-cell thing, a multiblock), rock past grade 3 (an iron pick's: every ore of the age, not the deep
  rock waiting for grade 4), a face's edge or the world's floor.
- A `use` of 4000 W (a small rock drill's motor), drawn only while it has rock ahead, digging at the share it gets: a cell takes its
  hardness over 3 (a pick's dig time, 0094; stone 2.5 s). The cell goes to air at once (no rubble left, no crack loosening its
  neighbours); it gives what a pick's two digs would (its rubble, a yield, else its drop) into the holder behind it, or down a chute
  there, else laid there. `["PMP", "PBP", "P P"]`: 5 steel plates, an electric motor, a steel drill bit.
- Not saved: the seconds on a half-dug cell (it starts that cell again after a load).
Alternatives rejected: a drill that moves itself through its hole (a moving machine: its network, its output and the cell it leaves
would all follow it); digging a column down (the prospecting drill's way; a horizontal line feeds a chest at its back and suits a
tunnel or a quarry face).

### The electric motor turned, and the steam turbine [0487, 2026-12-18]
- The electric motor has a turned twin, `electric motor 1` (block 876, turn 1), as the portable boiler has, so it faces a shaft along
  either axis of its face; a turned twin is its row's machine in data/power.toml (`Machines::of`), as in data/shafts.toml.
- The `steam turbine` (block 877; formed, the `boiler turbine`, 878) is a piece any outer casing of the steel boiler may be, as the
  generator (0434). Formed it is a `dynamo` of data/power.toml with no shaft part: its full rate is the share of its fire's full steam
  its boiler boiled, so it is held to the steam the boiler makes (half its water, half its power). What its network asks of it is taken
  from the boiler's shaft (`steam_share` less it), and counts as steam used for the boiler's pressure.
- 15 kW by wire at full steam (taste default): 5 % of the steel boiler's 300 kW fire, five times its piston's 1 % and six times the
  generator's 2500 W. A real small turbine set turns 20 to 30 % of its steam's heat into power (60 kW here), past what a thick cable
  carries; the steam engines here are Newcomen's, so the turbine stays at a few times them. `["SBS", "BGB", "SBS"]`: 4 steel plates,
  4 bronze plates (its nozzles) and a generator.
Alternatives rejected: a turbine as a load on the boiler's shaft (the piston's 3000 W would cap it); a steam pipe to a turbine apart
from the boiler (a new consumer of the pipes' steam).

### The sorter, and a shaft machine at full rate draws nothing by wire [0485, 2026-12-18]
The Electric age's sorter (docs/plans/electric-age.md A), on the conveyor and holder code as it is. Defaults (taste):
- The `sorter` (blocks 872 to 875, its four turns): a belt of data/shafts.toml, so it runs on its line as a conveyor does. Its
  filter is a holder's one slot (`shows`, 0419): the place button with an item in hand puts one of it on the gate, with the hand
  empty takes it back; kept and told as a holder's slots are, so saved and sent with no new format, and it lies there when dug.
- A stack of that item past the sorter's middle goes off its left side (the model's tray: +j for turn 0): into a holder there or
  under chutes there, else laid on the cell there (a belt carries it on); a solid cell with no holder there keeps it going straight.
  The rest go straight on as on a conveyor. `["IFI", " C "]`: 2 iron plates, a steel plate, a conveyor.
- A shaft machine with a `use` row (0483) draws by wire only while its shaft turns it under its full rate (the review of 0484).
Alternatives rejected: a filter window or a chat command (a new message and window); steering the stack by the belt's own speed
in `belt::touched` (the filter on the client's world too, for a sideways push the server can do in one move).

### The Electric age's materials and machines, from the first grid to the Compute Box [0483, 2026-12-17]
The developer's call: the age ends at the Compute Box, made of parts (0482); the chain below is data only
(`docs/plans/electric-age.md` B). Each machine is a `driven` furnace with a `use` row (the vacuum pump's pattern), so it works at
its network's share. Blocks 840 to 846. Defaults (taste unless real is said):
- By wire: crusher, sawmill, trip hammer, wire drawer draw 180 W (their shaft's 150 W through an 85 % motor).
- `lead-acid battery`: a `store` of 1.04e7 J (real: four 12 V 60 Ah car batteries) at 3000 W; lead plates (trip hammer), glass,
  wire and `sulfuric acid` (2 crushed galena over a water bucket at 800 C, any closed fire; shortcut: the roasted lead is lost).
- Ore line: `ore washer` (500 W) 2 crushed ore into 3 `<metal> concentrate`, `centrifuge` (1500 W) 1 into 2; a concentrate
  smelts as a crushed ore. One concentrate a metal (copper, tin, iron, lead), not one a mineral.
- Aluminium (real route, light): `bauxite` crushed, `alumina` leached in the ore washer (shortcut: no caustic liquor), the
  electrolyser at 960 C on coke (Hall-Heroult) to 4 `aluminium ingot`; `aluminium plate` by the trip hammer. The plan's
  `aluminium` is the item `aluminium ingot`, as every metal's.
- `plastic`: Bakelite, 1 plank and 2 coal lumps at 160 C in any fire (real: phenol of coal tar, formaldehyde of wood spirit).
- Silicon: `quartz` crushed from quartzite and quartz-veined rock rubble (gold quartz rubble gives `gold nugget`s, so gold is
  found by the crusher); `arc furnace` (20 kW) 25 quartz and 16 coke to 1 `silicon` (the existing item, 12.5 kmol); `crystal
  puller` (8 kW) 1 silicon to 4 `silicon boule`s of 80 kg; the sawmill a boule to 64 `silicon wafer`s; `chip fab` (3 kW) a
  wafer and a gold nugget (bond wires) to 16 `chip`s. The arc furnace (to 2000 C, silicon at 1900) and the puller (to 1450 C,
  the boule at silicon's 1414) are heated by wire ([draft] Electric heat): each wants nearly its full power to work at all.
- The Compute Box: `circuit board` (copper wire on plastic), `memory` (3 chips, solder, a board), `aluminium case` (8 plates),
  and `compute box` (2 chips, memory, 2 wire, a board, the case) at a workbench: a block (846, no window) and an item.
- Journal: an `electric` page each for the battery, washer, centrifuge, aluminium, plastic, quartz, arc furnace, crystal puller,
  chip fab, the parts and the Compute Box; the main path runs from the lamp through the battery to the Compute Box.
- Their item models and the blocks' textures are drafts (`tools/paint_electric_items.py`, `tools/paint_textures.py`); the
  machines' models come from the models part.
Open: the energy each work books is real (arc, electrolyser) but its seconds are play's; the developer's play-test sets the pace.

### The chemical reactor, the electrolyser by wire, chips bonded with aluminium [0489, 2026-12-18]
Following the developer's calls of 0488, in data. Defaults (taste unless real is said):
- `chemical reactor` (block 848): a glass-lined steel vessel, its stirrer an electric motor (`["SGS", "WMW", "SPS"]`), a
  `powered` furnace to 1000 C at 5000 W, so the acid's 800 C roasting is reached at 80 % of its power. `plastic` (160 C) and
  `sulfuric acid` (800 C) are its works alone (`machine`), no longer any fire's. Its journal page leads to the battery and to
  plastic on the main path.
- The electrolyser is `powered` (no fuel, no `electric` flag, no `hrr`) at 10 kW, to 1750 C: molten regolith's 1400 C at
  80 %, aluminium's 960 C at 54 %, water's 80 C at once. Its works and their real heats are unchanged; the hearth's shortcut is
  gone.
- `aluminium wire`: the wire drawer draws an aluminium plate into two coils, as copper's. The chip fab makes 16 chips of a
  wafer with either a gold nugget or an aluminium wire (real: most chips of the 1970s were bonded with aluminium).
Left as it is: the roasted galena's lead, until works give several outputs (0488).

### Works of several inputs and outputs [0492, 2026-12-18]
Following the developer's call of 0488 ("multiple inputs/outputs will be used a lot"). A melt or cast row's `with` and `out`
take one `[item, n]` as before or a list: `with = [[a, n], [b, n]]` is a second and a third input, `out = [[x, n], [y, n],
[z, n]]` up to three outputs, the first the main one (`Work::out`; the others `Work::also`, the third input `Work::third`). No
item twice among a work's inputs, outputs and mould. Slots: `furnace::IN3` 6, `OUT2` 7, `OUT3` 8 (`SLOTS` 9), after the six
that were, so saves and recordings keep their indices; a save's or an old server's shorter furnace is padded (`whole`, the
save's load). Inputs go in any input slot, one item each, nothing else there; output i goes to `OUTS[i]`, fixed, and a work
runs only when every output fits, giving all at once. Chutes and belts take from every out slot and put an item in the input
slot holding it, else the first empty one where it goes with what the others hold (`Furnace::agrees`), as shift-click does.
The window shows the third input and the second and third out only for a furnace whose works need them, or while they hold
something. Wire: `net::PROTOCOL` 0x7A_0017 (the furnace's slots grew and slots 6 to 8 mean something). The furnace row's
`electric` flag is gone (no row used it since the electrolyser became `powered`).
Given back: the galena roast's lead (2 crushed galena: 2 sulfuric acid and 1 lead ingot, a round play amount, 0490);
crushing gold quartz gives its quartz too (3 rubble: 4 gold nuggets and 4 quartz, as quartzite's crush).
Alternatives rejected: each output to the first out slot with room (a full one then fills the next and the window says
nothing of which is which).
Open: the window lays the second and third out where a crucible's fire shows its crucible and mould (no fire's work has
several outputs yet); no work takes three inputs yet, so the window's third input is untried in play; the recipe viewer
shows only the main output. Considered and left: thorium's rare earths and helium-3's baked regolith given back (either
loop would make its product cheap: a taste call).

### Optional Electric-age comforts: floodlight, fridge, electric oven [0491, 2026-12-18]
Optional pages, off the main path; amounts for play (0490). Defaults (taste):
- `floodlight` (849, its `lit` and `dim` states 850 and 851): a `use` of 500 W, dark, dim or lit by its share as the electric
  lamp (0442), its light [3.6, 3.4, 3.0] to the lamp's [1.0, 0.92, 0.80]. A block's light has no direction in data, so it is a
  brighter all-round lamp until light can be aimed (code). `["AAA", "AGA", "AWA"]`: aluminium plate, glass, copper wire.
- `fridge` (852): a chest's window and a `use` of 150 W. A `use` that is no furnace, motor or drill draws its watts always while
  on a network (the lamp's rule, `server::power`), so it draws all the time and keeps items; spoilage comes later (the
  developer). `["SSS", "SMS", "SPS"]`: steel plate, an electric motor, copper pipe.
- `electric oven` (853): a `powered` furnace to 300 C at 2000 W, drawn while it has work; the cooking fire's works (meat and
  fish at 150 C) and any fire's up to 300 C (the latex's rubber), no fuel; no crucible. `["SSS", "WGW", "SSS"]`: steel plate,
  copper wire, glass.
- No electric pump: the pump moves water by its shaft's drive alone (`server::boilers::pumps`), so a `use` row would draw and
  do nothing, and a block of its own needs that code too. Today an electric motor beside the pump turns it by wire (0484).

### Switches, breakers, the electric heater and the vent fan by wire; a shared wall's turbine [0495, 2026-12-18]
- `switch` (block 854) is a `wire` (16 mm2, 18 kW) that `opens` into `switch off` (855, no machine) and back: a right click
  parts the network there, as a door swings. Its open model is the switch's with the `knife` part turned 80 degrees out.
- `circuit breaker` (856): a `wire` (25 mm2, 30 kW) with `trips = 20000` and `tripped = "circuit breaker tripped"` (857, no
  machine) in data/power.toml: past 20 kW through it at a power step (its run's flow; at a junction all its runs carry into it) it trips,
  and the networks are built again; a right click resets it, and one closed opens by hand.
- A `use` row may name `does = "heat"` or `"vent"` (data/power.toml): it draws its watts always while on a network, as a
  machine at work (its `working` state, the Turning message). `electric heater` (858, 2 kW) gives what it draws to the open
  gas cells beside it (`Gas::heat`, the near gas of ADR 0254: a shut room keeps it, the open air stirs it back). The
  `vent fan` (200 W, was decor only) pushes from the cell behind it (against its turn) to the cell before it half a cubic
  metre a second at its full draw: `Gas::blow` moves that share of the cell's species over the air at rest (smoke, CO2, a
  deficit of oxygen as a negative) with their heat, and of its heat over the rest; the ledgers close. shortcut: a share of a
  cell moved once a second, not a face's speed in the gas's own step. Its recipe's stick is now a coil of copper wire.
- A `boiler turbine` in a wall two steel boilers share takes its part of each boiler's steam (each boiler's turbines share
  it alike), at most its full rate, each boiler booking what was taken from it (it drew on the first boiler only).
- The review of 0492: `Server::from_save` pads a furnace of fewer slots (`Furnace::whole`), so a recording's `Loaded` save
  keeps it a furnace.
Open: the switch and breaker are cubes that do not turn to a wall; the heater's warmth reaches the room only through the near
gas, which follows players (`KEEP`, 40 m).

### Switches and breakers face their wall; a turned twin is its own row [0499, 2026-12-18]
Context: placed, the switch and the circuit breaker did not turn to the wall. Decision: their four rows (`switch`,
`switch off`, `circuit breaker`, `circuit breaker tripped`) have `turns` (ids 890-901), placed facing the look; switching and
tripping keep the turn (`server::power` trips into the tripped row of the same turn). `Def::upright()` resolves a twin made
by `turns` through `faces` (the row it is a turn of) before `alike` and `drops`: before, a turned `switch off` resolved
through its `drops` to the closed switch and still conducted. Rows the file turns itself are unchanged.

### The Compute Box's screen: the base's power on a panel [0498, 2026-12-18]
Context: the developer wants to see the base's power use from a screen on the Compute Box. Decision:
- `screen` (block 859; `screen lit` 860 while its network gives power) is a `use` row of 50 W with `lit`, and the `compute box`
  is now a `use` row of 30 W (data/power.toml): a screen touching the box is one network node with it. Crafted at the
  workbench `["SGS", "SBS", "SWS"]`: steel plate, a glass pane, a circuit board, copper wire. Its block's `window = "screen"`.
  It is placed facing the look (`turns`: `screen 1`-`3` 902-904, `screen lit 1`-`3` 905-907); lit or dark it keeps its turn
  (`server::power`'s lamps judge a twin as its row, `faces`, and put back the same turn).
- Each power step keeps a `power::Reading` per network (`server::power`): made and drawn (the machines' use and the cables'
  loss) at the last sub-step, W; its stores' energy, room and what goes into them (out: less than 0); the five biggest users
  and sources by block name, summed over machines of one name (`power::top`; a dynamo's power at the share asked, a panel's
  at its last look). Each screen keeps its own history, a sample of made and drawn every 5 s, the last 120 (ten minutes).
- A right click on a screen opens its panel: `ToClient::Screen { at, open, reading }` (PROTOCOL 0x7A_0018), `open` on the
  reply to the `Use`, then once a second while the player is within reach; the client's `Menu::Screen` draws the sections
  in the F3 overlay's glass style (`hud::screen`), Back or Esc closes it (`ToServer::Close`). A reading is refused in words:
  dark (no power), no Compute Box touching it, or no step yet.
- The electric heater far from every player (past the near gas's `KEEP`) draws its 2 kW and is told working as near; its
  heat goes nowhere there, as a fire's breath far off, since the near gas keeps no cells far from players.
Alternatives rejected: a screen that reads every network of the base (needs a notion of "the base"); the history in the
network (it is built again on every edit, the history would be lost).
Open: the panel's history is lost when the screen is moved or the server
restarts (not saved).

### The geothermal well: rock heat that runs out [0504, 2026-12-18]
Context: the developer asked for a well that boils water on the deep rock's heat, the rock really cooling and the well fading.
Decision:
- `drill head` (1201) is a shaft load (torque 1200 N m at 0.5 rad/s); turning, it bores a `well casing` (1202) a metre every
  1.5 s straight down through solid rock, to 512 m or rock at 250 C. `well head` (1203, turned twin 1205) set on the bore is a
  shaft engine like the steel boiler (8000 N m at 1.5 rad/s, ADR 0441's steam share): its steam is the heat it draws over the
  full 300 kW, the water piped to any face (91 units a second at full, as the boiler).
- The heat it can give: `instruments::draw`, none at 100 C rock, the full 300 kW from 250 C, straight between; that sets its steam,
  so its shaft's torque. The heat it draws is only what its shaft's work costs at the steel boiler's rate (300 kW of heat for its
  best 3 kW of shaft, the engine's torque times speed over 4; `Shafts::put`, its line's work shared among its engines by the drive each gave, so on a boiler's line it pays only its own): with nothing
  on its shaft it draws its friction's few kW, a dynamo on 151 W of shaft some 15 kW. The rock is an 8 m
  cube at the bore's foot whose heat capacity is the stone's (data/thermal.toml) over `interior::LIGHT`; every joule drawn is
  kept in `taken` per cube and the rock is its rest heat less taken over that capacity: heat conserved. Under 250 C the draw
  halves in about 4.7 in-game days at full draw, more above (the flat part first). Taken is in the save (a tail flagged in
  `rigid.next`, with the liquefiers' tanks) and in the state's hash: one f64 per worked cube.
- The rock around warms a worked cube back by conduction, once a second over the world's seconds since the last (a time warp's
  many; the bore and the well's draw go by real seconds, as the power's machines): the cube as a sphere of its volume in rock without end
  (4 pi k r, the rock class's 2.0 W/(m K) of data/thermal.toml, basalt and granite's range), sped by `HEAT_PACE` as every block's
  heat. Left alone, a cube gets half its loss back in about 12.7 in-game days.
Alternatives rejected: a well that warms the world's live heat field (blocks off the near zone have none); a fade by a clock
(not conserved).
- Its panel's half-life is the days until it gives half of what it draws now, drawing that while the rock allows and the rock
  around warming it back (`instruments::half_days`, stepped an hour at a time, 120 days at most); "steady" when the warming back holds
  the rock where it still gives half or more.
Open: the bore is one column of casing.

### The air liquefier: the planet's air into liquid gases [0505, 2026-12-18]
Context: the developer asked for an Electric-age machine that takes the air and splits it by real boiling points into liquids that
boil off when warm, for cold and for the Space age's oxidiser. Decision:
- `air liquefier` (1204) is a `use` row of 20 kW. At full power it liquefies 0.2 m3 of liquid air a minute, a play amount (about
  a hundred times real for the power), split by the body's air's mole fractions into `liquid nitrogen`, `liquid oxygen` and `liquid
  argon` (data/fluids.toml: 808, 1141, 1395 kg/m3; boiling -195.8, -183.0, -185.8 C; heats of vaporisation), held in three
  tanks of four buckets (in the save; a tank whose liquefier is gone is dropped on load); full tanks stop it and it draws nothing.
  Their mass leaves the body's `Atmos`, no more than it holds, and the tanks get only what it took.
- A right click with an empty bucket fills it from its fullest tank at the liquid's boiling point (the bucket's fluid payload,
  ADR 0494); otherwise its panel. A bucket boils off by its heat leak (2 W per K over the felt air where it is, the heat at world
  pace over the liquid's latent heat), by one rule wherever a stack lives (a hand, a chest, a pile, a furnace, a loose stack on a
  belt or a death's), only holders with one looked at: in warm air in under a day; the boiled gas goes back into the body's air, or
  on a body without air is lost to space, counted. In a `fridge` the liquid nitrogen buckets share its 50 W leak, what else is in
  it stays as cold as them, and the fridge draws nothing while one is in (oxygen or argon alone: they share the leak, it draws).
- The journal's `liquid oxygen` entry in the Space age is pointed at by rocket propellant.
Alternatives rejected: liquids taken from the coarse air grid (it keeps no gases by kind); a fixed boil-off clock (not by heat).
Open: pipes carry no cryogenic fluid; a poured liquid does not boil; no quench yet; liquid argon has no use yet.

### Cooling, vacuum and the clean room [0513, 2026-12-17]
Context: progression.md's Electric steps 9 and 10 (the developer's picks, 2026-12-17); late machines are multiblocks, the chip fab one block
with a 4 x 4 x 4 model (ADR 0506 and its amendment). Decision (`engine::cooling`, `server::cooling`; ids 1500 to 1515):
- **Casing heat.** Every `use` machine at work wastes half its draw (`WASTE`) into its casing (25 kJ/K, a play time: the arc furnace
  hot in minutes); the casing gives 60 W/K to the air (natural convection off a cubic metre) and 300 W/K to water in a pipe or tank on
  each face (a water jacket), the water's heat booked in the pipes' own (units x C). Past 60 C it slows, to nothing at 120 C (a
  cut-out); a slowed machine draws less, so it settles: the arc furnace (10 kW waste) near 90 C at some half speed, the crystal puller
  short of the 98 % its melt needs; the chip fab and smaller ones stay cool. Saved ([draft] Casing heat and vacuum are saved,
  multiplayer-saves-and-data.md).
- **The loop.** Still water stirs its heat along joined cells (`Pipes::mix`, a quarter of the difference a second: a thermosiphon),
  only on the networks holding a radiator, a tower or a cell a casing warms (a boiler's line keeps its heat where it was). Heat and
  boiled water short of a whole unit are carried to the next second (`cooling::whole`), so a jacket a few degrees warm still cools.
  A `radiator` (1500) is a pipe cell whose fins give 1/8 of its water's heat over the air's a second, sixteen times a bare pipe's play
  rule (ADR 0445). The `cooling tower` (multiblock, 3 x 3 x 3 of `tower slat` round its `cooling tower interface`, 1501 to 1510) forms
  a tank of the pipes' water that sheds up to 100 kW by boiling water off at the real ratio (2.26 MJ a kg over 4.19 kJ/kg K: 1 kg cools
  540 kg by a degree); the boiled water goes into the sky's (`vapour`), so the tower is fed by a pump. It plumes while its water is 30 C
  or more (the client, from the pipes it is told).
- **Vacuum.** The `vacuum pump` holds a pressure: pumped toward 0.1 Pa (a two-stage rotary vane's floor) at 0.08/s of its share
  (air to 1 Pa in some 2.5 minutes), leaking back 1/600 a second when stopped; the air's start is the body's whole air's pressure. It
  seals tubes only under 1 Pa; a `crystal puller` needs 2 kPa and a `chip fab` 1 Pa from a pump on a face (of its body, for the fab),
  and draws nothing waiting; a pump draws while a machine beside it has work.
- **The clean room** is a free-form sealed room, not a multiblock: a clean room is the building round the fab, its size the player's,
  and a pattern cannot hold air cells. Every 5 s (each fab in its own second of the five, by its cell) the air cells the fab's faces
  open on are filled deep first (non-solid blocks pass) to 4096, and 16 cells from the fab on any axis; more, further or off the face,
  and it is open, found in a few dozen cells. Particles of 0.5 um a m3: the open air's ISO 9 (3.52e7) times the smog over the sky (1 + its optical depth), plus
  the near air's smoke (7e16 a kg); shut, 0.3 of that; each `air filter` (1511, 300 W, on the room's face) cleans 64 m3 to 1e-4 of it
  (HEPA). Good chips are 1/(1 + n/1e6) of the work (Murphy's yield): 3 % in the open, 9 % shut, over 99 % filtered (ISO 5).
- **The chip fab** (845, now turned to face its placer, twins 1513 to 1515) stands in 63 `chip fab body` cells (1512: solid, drawn by
  the fab's model), 4 deep, one to its left and two to its right, 4 high; placed where any cell is off its face,
  over the top or under the floor, not air, wet, or holds a player, an animal or something lying or moving, it comes back out as an
  item. Any cell of it gone, by a dig, an area dig, lava or a meteor, takes it all and pays exactly one fab where it stood (a dig of its
  cells pays nothing itself). A fab on a body not loaded waits for it, as a furnace does.
- The look-at panel reads it (`ToClient::Gauge` after `ToServer::Look`, protocol 0x7A_001B): `Heat`, `Speed` while slowed, `Vacuum`,
  and a fab's `Air ISO n` and `Good n%`.
Alternatives rejected: a separate vacuum gauge block (the pump carries its gauge; the panel reads it); a clean-room multiblock
(above); real radiator conductances (the pipes' own play rule already sheds more than a real finned panel).
Open: models and paintings are Claude's drafts; the rest of the chip fab's body is not a use target (aim at the fab's own cell);
the tower's plume is the client's guess from the water's heat, not the server's boiling; the fab's air reads the live weather's smog, so a replay holds only
with the same weather.

### Bare wire leaks, the multimeter reads, refined copper conducts [0512, 2026-12-17]
Context: Electric age steps 2 and 6 (progression.md), picked by the developer 2026-12-17. Decision:
- `bare wire` (1300): three copper wire laid bare make three; 1.5 mm2, 4.8 kW (bare in free air sheds heat better than the
  coated cable's 3.6 kW). Power rows may say `bare = true` (it and the `bus bar`). A bare cell wet now leaks to ground at the one
  240 V: 1000 ohm a metre in rain (over 0.1 mm/h) open to the sky (fire's `open_sky`), 58 W; touching standing water on any
  face, 60 ohm (a metre-long rod's resistance to earth in fresh water of about 50 ohm m), 960 W. A wet cell is a node of its
  network's graph (`Graph::tapped`; the networks are built again when a cell turns wet in a run), its leak a demand there served
  at the network's share and booked as loss, so the cable feeding a short carries it, overloads and melts by ADR 0440's rule.
  A cell found wet in a run makes only its own network's graph again, at the step that finds it, and stays a node until it
  has been dry 60 s, so rain coming and going builds nothing again. A short fizzes (a cable event a second, at most 4 a network,
  only while current flows). The rubber-coated `copper cable`, the thick cable and every other wire never leak:
  rubber from the rubber tree is the early coat (no tarred cloth or enamel).
- `multimeter` (item, iron plate, glass, copper wire, a steel ingot, a rare earth magnet until 2026-12-22): only with it in hand does the look-at panel read a
  cable's `Flow`, `Loss`, `Leak` and `Warm`, and a machine's watts now of its rating (`Wire -45/60 W`; the server's
  `ToClient::Cable`, which gained `leak`, PROTOCOL 0x7A_001A, sent for any machine looked at). Without it a cable reads its
  rating and what can be seen: `Short`, `Smoking`. This takes the always-on reading of ADR 0443 away: a taste call left open.
- Copper's resistivity: the crucible's copper 2.15e-8 ohm m (80 % of pure copper's conductance: its iron, arsenic and sulfur),
  so every cable so far loses a quarter more than before (100 m of thin cable at 3 kW: 7.5 %); `refined copper` (item) is
  plated in the electrolyser (8 copper ingots and 1 sulfuric acid at 60 C, 60 s, 1e7 J: a tankhouse's 0.3 kWh/kg) and is
  1.72e-8 (`refined = true` on a power row). `refined cable` (1301; three refined copper over three rubber make two): the thick
  cable's 16 mm2 in refined copper, a fifth less loss and 20 kW (18 kW times the square root of 1.25).
Alternatives rejected: a second readout for the meter (the look-at panel and `ToClient::Cable` carry it); salt water a dead
short (one fresh-water figure for now).
Known limits: wetness comes from the live weather, so a replay can leak apart from its run (the same class as the balloon's
wind; the weather's hash shows it); worlds from before this entry find every cable a quarter lossier (old worlds may be dropped).
Open: whether a cable's reading needs the meter; wet blocks (mud) do not count, only water; sea water shorts as fresh water does.

### Transformers and power poles: one high tier for long lines, strung by hand [0517, 2026-12-18]
Context: the developer's pick (2026-12-18), Electric step 8 "Big power": lines between bases worth building, since power is the limit.
Decision:
- One more voltage, a pole line's 11 kV (`engine::power::HIGH_VOLTS`); every cable and machine stays at the one 240 V. A wire row may
  say `high = true` (a pole) or `steps = true` (the `transformer`); its `Kind::Wire` carries a `tier` (Low, High, Steps). A high cell joins
  by touch only another high one or a transformer (`power::joins`), so a pole beside a cable or a machine is not on its network.
- The model stays watts at 240 V: a high wire's resistance is kept referred to 240 V, its copper's times (240 / 11000)^2 (the same
  power at 11 kV is 1/46 the current), so the graph, the loss, the heat and the meter are unchanged. 200 m at 240 V: thin cable at
  3 kW loses 448 W (15 %), thick at 10 kW 467 W (4.7 %); through a transformer at each end and 200 m of wooden-pole line at 10 kW, 19 W
  (0.2 %), nearly all of it the transformers' windings.
- `transformer` (1600; two porcelain insulators, two copper wire, five steel plate): 100 kW, its windings about 1 % at that (a metre
  of 4 mm2 copper at 240 V). `wooden power pole` (1601; insulators, copper wire, two logs) 25 mm2 line, 1.5 MW, reach 24 m;
  `steel power pole` (1602; insulators, copper wire, steel plate) 50 mm2, 2.5 MW, reach 48 m. The line is bare copper on porcelain:
  it never leaks.
- **Lines are strung by hand** (the developer's call, 2026-12-18): the `line coil` (item; two copper wire and a stick) used on one pole
  and then another strings a span between them, one coil a span, if they are on one body and their centres at most the shorter of
  their reaches apart (any two cells, side by side or across a corner, up to it; `power::spannable`, measured on the server). The coil
  used on a strung pair, or a pick used on a pole, takes the line down and gives the coil back; a pole dug or built over drops its
  lines' coils where it stood, and one swapped for a pole of less reach drops those now past it. A creative player pays the coil too
  (else a line strung free gave a coil back when taken down). Only strung spans exist. Each span is an edge of the network's graph of its metres of line.
- The spans are the server's (`Power::spans`), saved as a tail after the balloons (`SPANS_BIT`), and sent whole as `ToClient::Spans` on joining and after every change (PROTOCOL 0x7A_001C).
  The client works out each span's eight pieces of sagging line once, when the list comes (a dark line crossarm to crossarm, 4.4 m over
  each cell, `LINE_UP`, sagging a fortieth of its length), and draws them each frame. A span on a body not loaded yet is kept by a load.
- Save version 28 (the review, 2026-12-18): the flags of the tails after the rigid bodies are a word of their own before the bodies;
  27 and older kept them in the top bits of the bodies' `next` (bits 21 to 31), which capped the body ids (about a day of belts on
  a busy server) and would have read an old save's ids past 2^20 as flags. Old saves read by their version, as before.
- `porcelain insulator` (item): one clay fired at 1250 C for 60 s (a melt: a bloomery or an electric furnace, not a campfire).
Alternatives rejected: poles that link themselves to the nearest in reach (the first version of this entry: two grids near each other
merged by accident, and the server and the client had to agree on ties and rounding); voltage as a number on every network (one tier is
all a long line needs).
Amends: 0303's "no voltage tiers" (vision-and-scope.md, progression.md: but this one).
Known limits: the spans go to clients whole, not as deltas.
Amended 2026-12-18 (the developer: lines interactive and with collision): each span's sagging line (its eight pieces, `engine::lines::curve`)
and every pole's post (to 4.5 m over its cell's floor) and crossarm are thin capsules in `World::lines`, bucketed by 4 m cubes of space,
kept by the server's world and each client's from the same spans: `phys::blocked` meets them (players, animals and bots' steps; not
rigid bodies or vehicles yet), so a line is walked into and stood on and a pole is not walked through. A span whose line passes through
a solid block is refused ("blocked"); a solid block is not placed in a line's, a post's or a crossarm's cell (`edit::changes`, as where
a player stands). The aim's ray meets the lines (`Lines::ray`, 0.2 m round them): the line nearer than the aimed block is outlined,
`ToServer::LookSpan` reads it as its own edge of the graph (`ToClient::Cable` at its first pole; panel: flow, loss, metres), and
the place button on it with the coil or a pick, `ToServer::UseSpan`, takes that one span down and gives its coil back (PROTOCOL 0x7A_0023).
The review (2026-12-18): a pole or a span whose pieces would meet a player's or an animal's box is refused ("in the way"), and a box
already inside one (a ride into it, a spawn on it) takes any move that leaves it no deeper in, so nothing is held for good; the index
adds and takes away one span's or pole's pieces, not built again whole (a change at 2,000 poles 29 ms to under 0.4 ms).
Open: more than one high tier; a transformer's hum; a span's line cut by what falls on it.

### The windmill: blades built on a bearing, turned by the live wind [0518, 2026-12-18]
Context: the developer's pick for the Electric age's Big power, then "make the wind turbine work like the create mod" with "windmill
blade blocks (which are also thin) ... since this will be a modern windmill", and on the first film "the windmill looks suuuuuper
ugly" (the developer's calls, 2026-12-18); a fresh review of the first version.
Decision:
- `windmill bearing` (1620, turned twin 1621) is a shaft engine of data/shafts.toml whose axle runs along its turn, drawn as a white
  streamlined nacelle whose tail covers a shaft joined behind it. `windmill blade` (1622, twin 1623) is a slim white blade (decor,
  model, thin as a pane, its broad face across the axle). `windmill hub` (1624, 1625) is a white spinner. The look is a modern
  turbine's, smooth and white, not the riveted machine casing.
- Windmills are free-form (the developer, 2026-12-18: "general blocks that look good to make as parts of the windmill but no fake
  ladder"): only the bearing, the hub and the blades are the windmill's own; the rest is general blocks. `white steel` (1626, four steel
  plates make 4) is a smooth off-white full block; the blockcutter cuts it into slabs, stairs and columns as any full block, which is
  why there is no special round tower block (a `wind tower` model was tried the same day and dropped: one general block and the
  cutter cover it). The existing `iron ladder` (ADR 0419) climbs it.
- Blades in a straight row join into one tapered blade (`engine::links::blade`, drawn by the client placed and turning alike): a root
  next to the hub or frame (round, flaring to its widest chord), middles, a tip at the free end; a blade alone is drawn whole. The
  player still builds any pattern; `/windmill` builds what a player could: a white steel tower with an iron ladder up its side, the
  nacelle 18 m up, a hub and two straight blades of 9, so nothing staircases; it refuses where anything stands in its place.
- 2026-12-26, Claude's choice, to judge: the blade has a real one's shape (a round neck, a wide shoulder, a thick nose and a thin
  trailing edge, a drawn-in tip; `tools/box-models.py`) and narrows evenly from hub to tip, each cell 8 % slimmer than the one before
  it by its place in the row (`links::blade`). An arm straight across a bearing with no hub narrows both ways from its middle.
- Used, the bearing gathers its rotor from the end of its axle with more blades: only cells 1 to 3 layers out along the axle and within
  12 m of it, the blades and the frame (hub, steel, iron, planks, logs) on the path to them that crosses the fewest frame cells (so a
  tower, a wall or a tree beside the blades stays), at most 256 cells, folded over face seams. Used again, the body turns on to its
  nearest quarter turn; each cell goes back to its place by its grid steps from the bearing, else to the nearest free cell round it or
  up to 8 over it (as `rigid::settle`), else it drops as an item. Nothing is ever deleted.
- The body is a debris body of `rigid::Bodies`, moved by the server about the axle and taken out of the solver's step while it turns
  (its own spin is not kept: saved at rest): after a load a bearing claims the body whose own empty cell, at the end of its box along
  the axle, holds the bearing's middle, the axle along the body's own x or y; one no bearing claims falls from rest and settles back
  into blocks as debris does (no save format changed). The line's work is shared by its engines' drives, the rotor's step-end
  correction its own (`shaft::shares`). The drawn turn is held to 1 rad a tick so the client's eased pose always turns
  forward; the shaft's speed is not.
- Physics: the blades sweep a disc to the farthest blade's edge (R); Cp = 0.45 x min(1, cover / 0.06) (a modern rotor's solidity).
  The wind along its axle v cos (it never yaws) gives the rotor `shaft::Now::Wind`: torque T0 (1 - omega / omega_run) with
  omega_run = 7 v / R (tip speed ratio 7 runaway, 3.5 at best) and T0 = 2 rho A v^2 R Cp / 7, whose best is 1/2 rho A v^3 Cp; none
  under 3 m/s, held at 12 m/s, furled past 25 m/s at the hub. The shaft step takes its drive at the step's end (its slope implicit, as
  a following load's) and adds the rotor's own inertia (each cell's m r^2 + m/6: a blade 50 kg, frame 200 kg) to the line's, so a big
  rotor neither overshoots its runaway nor gives more in a step than its best. The wind is the weather grid's layer at the hub's height
  over the sea (a forced `/weather`'s at least; `/weather windy` forces 8 m/s), times (h / 10)^(1/7) over the land; rho from the
  station's pressure and temperature.
- The demo (18 blades, R 9.5 m, A 284 m2, Cp 0.45): 17 kW at 6 m/s at the hub, 78 kW at 10, 135 kW from 12; it runs away unloaded at
  61 rpm in an 8 m/s wind (8.7 m/s at its hub), 84 rpm from 12 m/s. A 23 m rotor in 12 m/s tops at 0.94 of its runaway and 0.996 of
  the wind's power in any tick (test).
Alternatives rejected: a fixed turbine model on a tower that yaws (the developer's first brief, replaced the same day); cloth sails
(the developer: a modern windmill); blades as full cubes and a three-bladed staircase rotor (the developer: ugly).
Open: blades pass through what is in their way; no wake or shelter; a three-bladed rotor needs diagonals, which staircase; a turning
mill's output follows the live weather, which a replay does not reproduce (as wind aloft and cable wetness already).

### Battery hand tools: a drill, a chainsaw, an angle grinder and the pack they share [0520, 2026-12-18]
The developer's pick (2026-12-18); the numbers are taste defaults.
- A tool material may name `watts` (W drawn while it digs) and `metal` (it fits only blocks whose `sound` is `metal`: machines, metal
  blocks, cables, rails; whatever `tool` they name). A battery tool is a tool only while a `battery pack` with charge left is carried
  in the hotbar, the ape's rows or the offhand (`items::pack_carried`, the first such slot); with none it digs as a bare hand. Each block
  it digs takes `watts * hardness / speed` J (its dig time) from that pack, the rest from the next if it runs dry (`items::drew`).
- `battery pack`: an item row's `battery = J` (300 kJ, a big cordless pack's 80 Wh); its stack's payload is the whole joules drawn, so
  one made is full, and moves, piles, chests, saves and the wire carry it as a tool's wear (no save or protocol change).
- `electric drill` (pick), `chainsaw` (axe), `angle grinder` (pick, `metal`): speed 20 (2.5 times steel's 8, the most a material
  may be), steel's grade 3, 6000 uses; 500 W, 2 kW and 1 kW. The drill takes rock's rubble at its speed too, as the steam drill does. Granite (9 s by hand) takes 0.45 s and 225 J with the drill, a log
  0.1 s and 200 J with the chainsaw, a steel block 1.25 s and 1250 J with the grinder: about 1300 granite blocks a pack.
- `charging bench` (block 1660): a chest's window and a `use` of 1 kW with `does = "charge"`: it draws only while a pack in its slots
  is short of full, and what it gets at its network's share fills them, the first first (`server::power`).
- A space suit's battery is filled at the same bench ([draft], 2026-12-24; until then nothing filled it, and an empty suit had to be made anew). Its air stays the
  oxygen tank's, and the lunar armour helium-3's. Rejected: a worn suit filling by itself near base power (it hides where the charge comes from). The default is
  Claude's, not judged by the developer yet.
- In hand they shake as the steam drill does (the `drill` swing of `data/hand.toml`) and sound its `drill`; no steam puff.
Alternatives rejected: the pack clipped into the tool (a swap is then a craft or a key, and a tool's payload already counts its wear);
a pack worn in the back slot as steam is (it would take the pack's place).

### Cryolite: the smelter's bath, made from fluorite [0521, 2026-12-18]
The developer's call (2026-12-18): the aluminium smelter works in a bath of molten cryolite (Na3AlF6), as a Hall-Heroult pot does.
- **Fluorite** (block 64, CaF2, its rubble 199, the last id kept for rubble): hydrothermal veins in the basins, folded belts and shields
  (`fluorite vein` in data/minerals.toml, an appended kind: 80 veins of 200 blocks on the 4 km planet, 15 to 80 m down, a bleached and
  quartz-veined halo, no sample; rock-minerals-and-ore.md), placed by its rock alone (nothing near the spawn but copper). Old worlds get
  its veins in unedited rock on their next load. It counts as `fluorite` to the prospector.
- **The chain** (data/recipes.toml): 3 fluorite rubble crush to 4 `crushed fluorite` (crusher, 12 s); 2 crushed fluorite, 2 sulfuric
  acid and 1 alumina give 2 `cryolite` in the chemical reactor at 250 C in 30 s (CaF2 + H2SO4 -> CaSO4 + 2 HF, then
  6 HF + Al(OH)3 + 3 NaOH -> Na3AlF6 + 6 H2O, real synthetic cryolite's route). The acid is the galena roast's (ADR 0490's chain).
- **The bath is a charge, lost slowly:** the smelter's work takes 8 alumina, 8 coke and 1 cryolite for 32 aluminium ingots in 120 s (240 until 2026-12-25)
  (1.6e9 J booked): the bath goes at an eighth of the alumina's rate, a round play amount (ADR 0490; a real pot loses some 20 kg of
  fluoride a tonne of aluminium). Without cryolite it stands warm and makes nothing. Cryolite goes in the third input slot.
Alternatives rejected: natural cryolite as a mineral (a single deposit on Earth, worked out in 1987); a bath kept by the smelter that
wears by a fraction each batch (engine code for one machine; a batch of 8 reads the same to a player).
Known limits (shortcuts): the hydrogen fluoride is no item, made and taken up in one vessel; the sodium is the washer's caustic liquor,
not followed (as for alumina); the gypsum is not given; a batch waits for 8 alumina.
Open: aluminium fluoride and hydrogen fluoride as items, when another chain (etching, fluoropolymers) wants them.

### Any liquid in the pipes, one at a time [0525, 2026-12-18]
The developer's call (2026-12-18): "Make it so any liquid can go through pipes." Decision:
- A line (pipes and tanks joined face to face, `engine::pipes` network) holds one liquid of `data/fluids.toml` at a time, its kind;
  an empty one takes the first that comes. A different liquid is refused at every way in (a bucket, a machine, a pump: water only),
  told why in the chat; drained dry, the line takes any. Two liquids never mix in one line (mixing is not modelled): a pipe that would
  join two lines of two liquids is not laid.
- The liquid's own row sets what the pipes already use: its density scales the pressure shown and the bursting pressure's head
  (oil 0.85 of water), its viscosity (times water's) the drag a link loses a step. No new data file: the rows of `data/fluids.toml`
  and their schema and tests are the table.
- Hot liquids are refused, not let fail the pipe (the simplest correct rule): a copper pipe (bare, lagged, clear, radiator) takes up
  to 250 C, where copper has lost about half its strength (over the 201 C of steam at its 16 bar burst); a steel pressure tank, the
  welded tank and a boiler's inlet up to 450 C, where carbon steel starts to creep. Lava (1150 C) and every molten metal stay out of
  copper; molten tin and lead fit a steel tank alone. A copper pipe is not laid onto a line hotter than it takes.
- A bucket on the cell beside a pipe or tank pours into or scoops from that line, the whole line filled no higher than the cell it is
  poured at (`Pipes::put`), what does not fit left in the bucket. A machine (not a boiler) with an empty or part full bucket in an
  input slot beside a pipe fills it to a full bucket at once from the line when one of its works takes that liquid's full bucket
  (`Items::filled`): the recipe's liquid input comes by pipe, the bucket its vessel (no bucket made). Pumps lift only water; steam,
  boilers, wells and cooling towers are water's alone.
- Save: the liquid of each cell of a line other than water, `(Block, u8)` by cell, in a tail of its own after the pole lines, flagged
  by bit 18 of the tails' flags word; a save without it loads its pipes as water (VERSION unchanged). Wire: `ToClient::Pipes` carries
  each cell's liquid kind, protocol 0x7A_0024. The clear pipe draws a liquid other than water in its row's colour (3-3-2 bits in
  `vs_model`'s piece word), and the look-at panel names it.
Alternatives rejected: a pipe that softens and bursts under a hot liquid (more code, no play gained over a refusal); mixing in one line.
Two lines of two liquids joined all the same (a drag's row is checked as one placement, so only two players' cells in one tick or a
boiler's port formed between them): the joined line holds one liquid and a cell that held the other pours it out where it stands, as a
dug pipe does (`Server::pipe_net`); nothing is relabelled, the water ledger holds.
Known limits (shortcuts, the review): a machine's casing heats and a radiator cools any liquid as water (`cooling.rs`); a bucket used
beside a pipe always goes to the line, refused or not (no pour on the ground there); a line's liquid is found by a pass over every cell
(`Pipes::kind`), so loops over the cells are quadratic (row in `docs/perf-debt.md`).
Open: cold limits (carbon steel brittle under about -30 C) and a liquid's own freeze or boil in a pipe; a tap block.

### The oil derrick and the refinery column [0526, 2026-12-18]
The developer's pick (2026-12-18). The `oil derrick` (block 1721; 15 kW by wire, `server::oil`) bores a cased well as the drill head
does (`well casing`, 1.5 s a metre at full power, to 200 m) until the cell under it is oil-bearing limestone; then it pumps crude into
its tank (16 buckets, kept with the works as the liquefiers' tanks, so no save change), U/30 units a second at full power while 256 or
more oil cells lie within 16 m of the well's foot, that share of it with fewer (the field's pressure falling); each quarter bucket
drained turns the nearest oil cell to limestone (the foot to casing): the blocks are the field's state. It draws only while it bores or
pumps with room in its tank. Its tank holds the crude, the crude drawn from the next cell and whether its well struck oil, so a load gives
the same field and no free crude; a field's cells are each one derrick's (two on one field split it); dug up, it pours its crude out
as the `oil` liquid. An empty bucket used on it fills with a bucket of crude: the copper bucket's is a row, `crude oil bucket`
(`full = ["oil", "bucket"]`, as the water bucket), any other bucket holds `oil` in its payload; its panel is a line of text (shortcut:
said as a panel's message). Crude is the `oil` liquid and the cuts are liquids too (`data/fluids.toml`: `naphtha` 740 kg/m3,
`diesel` 840, `lubricant` 880, viscosity 1, 3 and 100), so a bucket or a pipe (0525, one liquid a line) holds them; the column
still gives the cuts as cans (items) for crafting and burning (shortcut: no can poured into a bucket yet). A furnace work that takes a
full bucket's row (the water bucket, the crude oil bucket) whole takes only a full one (or a /give's, its units uncounted), and any
bucket kind holding a full bucket of that liquid stands for it, emptied where it stands (`furnace::is_input`; the review: a part-full
bucket gave a whole batch). The `refinery column` is a multiblock (`data/multiblocks.toml`): its
`refinery column interface` (1722) under five `column section`s (1730), one across and six high, formed into the `refinery column`
(1726, a powered furnace to 450 C, 30 kW) and `column tray`s (1731, a wire of 600 mm2 as the smelter's walls, so power comes in at any
section). Its works, round amounts (ADR 0490) on a light crude's cuts: `distil crude` (a crude oil bucket at 350 C, 30 s: a naphtha,
a diesel, a heavy residue, the bucket back), `distil residue` (a heavy residue at 400 C: a lubricant, a bitumen). A work gives no more
mass than it takes and a full bucket weighs its empty one (3 kg), so the cans weigh 1 kg, lubricant and bitumen 0.5. Uses: naphtha
(200 MJ) and diesel (225 MJ, play amounts) are fuels, over three coal lumps; `plastic from naphtha` (chemical reactor, 850 C, a water bucket for its steam, the bucket back: 4 plastic, so oil
is the bulk route and Bakelite the early one; the water is what lets the 4 kg weigh what it takes);
`copper cable in plastic` (3 cables, as rubber's: a grid recipe weighs what it takes); both chip works take a plastic (their packages); `turn ball bearings with lubricant`
(6 from a steel ingot, charcoal's 4); `asphalt` (block 1732, `["GBG"]` gravel and bitumen, 3), walked on `phys::ROAD` (1.3) times as
fast (shortcut: one block by name). Draft models: tools/paint_oil.py.
Alternatives rejected: a pipe network of several liquids at once (0525 keeps one a line); a derrick on a shaft (the late Electric age is by wire).
A derrick over a field another derrick draws on stops at its rock and draws nothing, never boring through it (the review: that
crude was lost). Known limits (shortcuts, the review): crude is counted from the field's cached cells before each is checked, so a
player digging a field's last cells away can leave up to a quarter bucket more than they held; a field is looked for again after a
load from the well's foot, a metre deeper, so its rate may differ a little; `furnace::is_input` asks every work that takes a whole
water bucket for a full one, not only oil's.
Open: the road's speed for vehicles (the buggy's); kerosene or gasoline as their own items; a gas fraction.

### Two or three things, one of each, are made in any arrangement (ADR 0603, 2026-12-23)
The developer, on a log laid over a saw: "have this and similar crafting recipes from now on be shapeless. more deliberate and
complexer crafting recipes can or should stay fixed". The rule is read from the row, no flag (`Recipe::loose`): a grid recipe of two or
three cells, no two of which take the same item, is matched by what lies in the grid, wherever each lies; the row still draws a
pattern for the viewer and Fill. So planks, plates, hafted tools, torches and leather, and every such row to come. A recipe of four
cells or more, or with a thing in two of its cells (tinder, campfire, the moulds), keeps its shape. One drawn 3 long still needs the
workbench. Two rows that some grid could match are refused at load, arrangements counted.
Alternatives rejected: a `shapeless` flag a row (every new row would have to remember it).
With it: a nugget stacks to 64 (was 16); plant fibre burns, half a tinder (1.4 MJ, 400 C).

### Triton gives power and Miranda gives cooling (ADR 0652, 2026-12-23)
Each is one block to place, no multiblock. The **geyser turbine** (3810) gives 200 kW without a pause, for no fuel, on the floor of a
geyser's mouth (within 3 m of its axis), and nothing elsewhere; turbines on one geyser share its gas. **Ammonia ice** (3805), in lenses 5
to 12 m under Miranda's coronae, makes the **ammonia radiator** (3811): against a machine's side it carries the casing's heat to the air
or the sky with 300 W a degree, as a water pipe does, but with no water, pump or loop, in vacuum too; at most 32 count on one machine.
It counts as the cooling loop an arc furnace and a uranium reactor need.
What makes antimatter is still the developer's to decide; nothing here does.

### A rover: one ready-made buggy, driven by its driver's client (ADR 0627, 2026-12-23)
The developer said yes to "a small buggy, so you don't have to walk across Mars or Luna". The numbers and the shape are Claude's defaults, not judged yet.
- **One item, no multiblock:** crafted, put down with the place button, taken up again with its battery as it was, its crate empty. Two seats (the driver
  first), a crate of 27 slots on its back. It needs no air. `engine::rover` holds the driving and its numbers, `server::rovers` the rest.
- **How it drives:** 15 m/s ahead, 5 back. It climbs a step of one block as a ramp (a smooth ramp in the world would need another terrain); two blocks stop
  it, and so does lava. Its grip goes with the root of the pull, never under 0.45, so a moon is slippery but not ice; it hops 0.25 m at most off a ledge,
  which is a longer flight on Luna.
- **The driver's client drives** (`rover::step`, 60 a second) and tells the server 20 times a second, as the camera drone's pilot does: no lag at the wheel. The
  server holds it to a rover's speed and to open cells and puts it back otherwise (`Seen::put`). One nobody drives is stepped by the server until it rests.
- **Its battery is told in metres:** 12 km full. The panel on its roof fills it in 40 minutes of full sun, a `rover charger` (block 3490, 2 kW by wire) within
  5 m in a minute and a half. An empty one crawls at 2.5 m/s, so nobody is stranded.
- **In a ship** it stands lashed to the floor it was parked on from lift-off until the ship is blocks again; nobody rides it meanwhile.
- **Saved** behind flag bit 3, a new tail (`RoverFile`, its crate with it, not among the chests). On the wire: `ToServer::Rover`, `ToClient::Rovers`, both last.
Rejected: a rover built of blocks like a ship (no multiblocks for now, and a ship's body has no wheels); the server driving it by the keys (a tenth of a
second late at the wheel); wheels with a rigid body's contacts (they catch on every block's edge).
Open: rovers, players and animals pass through one another; no harm from a crash; its boxes cast no traced shadow.

### Glass takes any lime: limestone, marble or shells (ADR 0715, 2026-12-26)
A bot played three new worlds and stopped at glass in all three: no limestone showed at the ground within 400 m, and the first circuit needs
glass. Limestone lies 14 to 470 m from ten starts, but under soil, and nothing tells a player where.
- **Marble rubble** does what limestone does: 4 sand and 1 of it give 3 glass.
- **Shells** lie on banks and beaches within 2 blocks of water (24 to 38 within 150 m of three starts) and wash up again in about two days: 4 sand and
  1 of them give 2 glass, as they are little lime. Rolled apart from the older things (`wild`), so none of those changes its place.
- With them the same three worlds reached the first circuit.
Rejected: limestone drawn to the start (it would move the ground, and lead with it); a prospecting tool set to limestone (a rock, not an ore).

## No longer holds
- 1 bog iron melts to 1 iron ingot, iron tools last 800 uses [0284], steel tools 1600 [0402]: replaced by [draft], Bog iron gives nuggets, iron tools last 1600 uses.
- The place button puts a thing that is no block, tool, food or seed down as a pile [0308]: dropped by 0699, The place button
  puts nothing down.
- 0402's conveyor turned by a shaft line, at the line's speed: run by wire (0559).
- 0556's belt that fills or empties a chest it touches by itself: a funnel does (draft, 2026-12-23).
- 0402's conveyor load of 8 every 2 seconds, its stacks loose bodies, and 0485's and 0488's sorter looking at the bodies that
  pass it: single items on two lanes, a sorter with nothing set splits (0556).
- 0513's casings and pumps not saved (a load started them at the air's heat and pressure): saved ([draft] Casing heat and
  vacuum are saved, multiplayer-saves-and-data.md).
- 0514's aluminium split from alumina and coke alone, 1 alumina for 4 ingots: in a cryolite bath, a batch of 8 ([draft] Cryolite).
- 0402's one-cell pump drawing from water in its own column or one beside it, up to 8 blocks under it through the ground: the
  offshore pump draws under its intake, following the water down to 24 (0516); an old save's pump still does.
- 0402's steam digger, its 3 x 3 hole of rubble into a chest beside it and its rod drawn down the hole: the prospecting drill (0478).
- Charcoal as a fuel for steel, and the bellows' 300 C over the fire (0399): coke, 80 C (0478).
- 0430's and 0434's places for a boiler's parts (an intake over a fire door, a generator at an axle's end, the valve in the top
  middle): any outer casing (0452).
- The `steel firebox` in the middle of the steel boiler's bottom layer as its heart, its shaft out at both ends of it (0402, 0429), and the
  pale blue outlines alone for what is missing (0429): its interface in its front, shaft outlets, solid blocks (0455).
- 0402's and 0429's one model over the whole formed steel boiler, its other cells drawing nothing: each piece is drawn as the block
  placed there (0450).
- 0440's melted cable left lying as its item (a cheap fuse), its cables' heat not saved, and its cable with no sound: the
  melted cable is destroyed, the heat saved, a sizzle and a snap played (0441).
- 0365's unsaved stores' charge and its networks with no wire loss, and 0402's and 0434's dynamo asked for all it can give or nothing
  (a load on its shaft only while its network wants power): a run loses copper's loss, a dynamo is asked for a share, the charge is
  saved (0438).
- 0438's "overheating is a later line": it still holds for the loss, capped at a run's limit, but a run past its limit now heats,
  smokes and melts (0440).
- The steel boiler's water bucket and its work "boil water for the steel boiler" (a bucket in 300 s, 0402), and a pump beside its wall
  filling that bucket (0402, 0418): it drinks by pipe through its intakes and boils by its fire (0430).
- 0425's "any pipe with room beside a hot boiler takes steam, its feed pipe too": not at a steel boiler's inlet's face, though a feed
  line joined to a wall pipe shares its steam (0430).
- 0402's steam up or not for the steel boiler's shaft: its torque follows its share of steam (0430).
- 0425's "a cell's steam loses 1/128 a second", whatever the air: the share follows how much hotter it is than its air, a
  lagged pipe a quarter (0445); and 0430's 91 units a second at 300 kW, whatever the feed: more with hot feed (0445).
- Creative's six tabs (nature, rock, ore, made, lamps, items), all derived but `data/items.toml`'s `made` list, their
  names on them, and the clothes down the grid's right side (0075): twelve categories listed in `[tabs]`, the ape's
  column (0424).
- Creative's nine tabs as bare icons over the grid with the open one's name on a line under them, one tab for every
  item, the Pack slot and the offhand left of the hotbar (0424's first form): a named list, the items in four,
  the two slots under the clothes (0426).
- The brazier (0419, family 5) and the sundial (0419, family 6, read by its gnomon's shadow): taken out (0422).
- The pressure tank as an item only (0402): it is a block on the pipes (0421).
- The copper pipe as an item, and a pump that only fills a boiler standing beside it (0402): the pipe is a block and
  carries the pump's water (0418).

- The fuels' seconds an item, one time in every fire (a log 40 s, a coal lump 80 s, charcoal 30 s, a stick 8 s): a fuel is an
  energy burned at its fire's power (0414).
- 0374's crusher as a stamp mill, and 0377's bearing and axle stub on its driven side: a roller on its own shaft (0391).

- 0294's water pouch and pot still (the clay pot, the damp fibre that `quenches`): deleted with thirst ([draft,
  2026-11-30] One need: hunger; nothing drinks, in `player-and-feel.md`).
- 0217's invisible V bucket, survival's pouring an old save's water and creative's scooping and pouring the `/fluid`
  chosen: the copper bucket is the one bucket ([draft, 2026-11-30] Dropping, putting down and the one bucket).
- 0288's hand axe (a flint over a loose stone in the grid, every kind at once): deleted by 0331.
- 0336's piles laid on the first denser liquid, floated up and down with it and drifted a cell down its slope once a
  second (`Server::float_piles`): every dropped stack is a loose body that floats by buoyancy (0341).
- 0110's knapping: flint struck 4 times on hard rock became a hand axe; the hand axe is a grid recipe (ADR 0288).
- 0074's 46 slots (the rows 10..36 a pack opens, the grid at 37..45): 64, the ape's own two rows first (ADR 0288).
- 0144's place button that picks up only with the hand empty: with anything that is no block (ADR 0288).
- 0115's "No bob for the arm or a model in hand" and its one swing for everything held: the hand bobs and each action
  has its own swing, and a block in hand is its painted cube (2026-12-06, above).

- 0240's card under the dock's list, with its Recipes and Uses tabs, pages, Back and Fill: the recipe window (ADR 0278).
- 0240's station of a work, the first furnace in the file hot enough: the coolest one hot enough (ADR 0278).
- 0234's least of 5 items a row for the list beside the window: 4, to leave the favourites a column (ADR 0278).
- 0251's fuel burning as soon as it goes into an open fire: fuel waits until a bow drill lights it (ADR 0283).
- The design's bloomery iron as a spongy bloom hammered at a forge, blown by shaft bellows: ingots straight out of
  the bloomery on charcoal (ADR 0284).
- 0141's Open "the bloomery ... another `[[furnace]]` row and window plus rows (nothing built)": built, on the
  crucible's window (ADR 0284).
- 0110's iron-nickel at grade 3 (and bridgmanite's, an iron pick's): both grade 4, out of iron's reach (ADR 0284).

- 0074's "a stack is 64 for every block": rock, rubble, ore and gossan stack 16 (0093).
- 0039's hotbar and "looking at" cubes drawing "8 x 8 noise in the block's colour only": they take the top's and side's
  painting means (0045) and fine faces' paintings (0113).
- 0074's creative grid 9 by 5 and six tabs of "tabs ... and a search": the grid is 9 by 6 and the search a field (0113).
- 0075's first build with the inventory on E: it is Tab (0075 itself, decided 2026-11-13).
- 0075's one-row panel and its clipped hint: replaced by 0113's window.
- 0075's piles drawn as still debris cubes of a quarter metre: replaced by 0114 (models, the block's own look at 0.2 m).
- 0110's line that flint shows its clutter model in hand: it did not until 0114 drew painted boxes on the instance path.
- 0110's "items have no slot pictures; cube with a cyan mark": replaced by pictures (0113, 0114).
- 0113's "cutout blocks as flat paintings": replaced by the cube with open holes (0114).
- 0113's tooltip placement above the slot: replaced by beside the slot (0114).
- 0114's first piles shade of four overlapping squares: replaced by one round shade (0114 review).
- 0115's cube dip of 0.18 s: replaced by the 0.25 s swing in the same ADR.
- 0115's pose constants `ARM_HAND`, `ARM_WAY`, `SWING_REACH`, `SWING_AIM`, `SWING_CHOP`, `SWING_S` and `models::swing` in the client: replaced by `data/hand.toml` and `engine::hand` [0172].
- 0139's recipe list (the Make column, recipes by `in`/`process`, `ToServer::Craft` as a make by name): replaced by
  0140; its copper tools, `leaves` and the hammer rule stand.
- 0140's crafting grid and viewer drawn inside the one inventory screen, the viewer under the hotbar at 11 x 2: replaced
  by 0143.
- 0141's four-slot furnace and cast row of copper only: amended by 0142 (five slots, casts by shape).
- 0141's one clay mould (2 clay side by side) and the cast chosen in the window, 0142's casts offered once a shape:
  a mould a shape, the mould the cast (0323).

### The inventory's mouse is Minecraft's with Mouse Tweaks [0529, 2026-12-18]
The developer's playtest (2026-12-18, bugs/2026-12-18_19-03-50): crafting felt buggy and irritating; the whole inventory is
to handle as Minecraft with the Mouse Tweaks mod. Kept: a lifted stack is still a count held against its source slot (no
cursor slot on the server, no wire change). Added on the client: a whole stack put on another item swaps and the other is
then held (ape's own slots, where the move is predicted); shift held with the button down sends every slot passed across;
a right drag gives a slot one more each time it is gone over again; the wheel over a slot sends one across (down) or
brings one back from there (up; into a crafting cell from the pack; `inventory::wheel_pulls`); the drop key drops from the
ape's slot under the pointer (Sprint held: the stack). Not done: the output taken onto the cursor (a click still crafts
into the pack), shift-double-click, a held stack gathering its like while dragged.

### The space age is one path, and a better engine is a bigger job [0564, 2026-12-22]
The developer asked for a guide from the first rocket to Mercury and one balance pass over what was built side by side. Numbers are
taste defaults, chosen overnight; raw cost is what is dug, by the cheapest way (`engine::costs`).
- The journal's main path runs on from the rocket parts: electrolyser, the first carrier rocket (which ends the Compute Age), satellites,
  the space station, the suit, above the air (a crew capsule or an own ship), the Luna probe, a ship, Luna, helium-3, titanium, superconductors,
  the fusion reactor, the fusion engine, Mars, its salt and its fuel reactor, Mercury, her magnets,
  robots, the space elevator. Venus is a side branch. Entries may be done by being somewhere (`journal.md`).
- `fusion drive core` is built in the rocket works of 64 fusion casings, 32 rare earth magnets and 64 superconducting tape: 330 raw, over
  the chemical `engine core`'s 230. It was 22 in the grid, a tenth of the worse engine.
- A `fusion engine core` takes two drive cores, not the four it had while one cost 22: some 850 raw, near four chemical engine cores.
- A `fusion casing` recipe gives 1, not 4: the fusion reactor costs 356 raw, not 96.
- The `multimeter` takes a steel ingot in place of the rare earth magnet: an Electric age tool needed Luna's ore.

### The machine works: bigger machines need a factory joined up [0580, 2026-12-23]
The developer: "the player to be needed to build multiple multiblocks and assemblers all connected so we have some early game automation"; of three
ways offered, the one where only the machine works makes the units, in the Electric age, the first hours left alone.
- `machine works`: 3 x 3 x 2 of bus casings round its interface, 20 kW, blocks 3400 to 3408. It joins 4 reduction gears, 8 motors and 64 steel plates into
  a `drive unit`, and 4 control boards, 16 cable and 32 plates into a `control unit`. That much steel on purpose: ore by the mining drill, not by hand.
- The mining drill cuts 3 x 3 (one cell wide before), 16 deep: 144 cells a setting. It leaves alone what is built, wet or too hard beside its line.
- `[[recipe]] assembler = true`: no hand's grid matches it, an assembler alone makes it. The `reduction gear` and the `control board` are such.
- The crystal puller, press, extruder, ball mill, cryocooler, machining centre, industrial assembler and quarry each take a drive unit; the chip
  fab, autoclave and induction furnace a control unit. Machines already standing are not touched.
- Not chosen: a shaft-driven one in the Steam age, or only larger amounts.
- The `ship engine`, `cockpit`, `fuel tank` and the two large ones' interfaces come out of the rocket works alone, no longer a workbench. Hull, windows and
  pads stay handwork. A "drive unit" and what follows ends 0562's rule that the first of each batch machine is cheap.
- **The dead-end check** (`costs::tests::every_step_to_lift_off_can_be_made_with_what_came_before`) walks the guide's main path from bare hands to a
  ship: each page's thing must be made with the tools, fires, machines and power of the pages before it.
- The early game's threats stay cold, hunger and bites; the guide aims at a small first ship. Both the developer's.

### Oil and a probe come before a flight [0581, 2026-12-23]
The developer's calls: rocket fuel needs oil, and a probe lands on Luna before a ship does.
- Kerosene is made in the refinery column alone: `kerosene from coal` is gone, and ships no longer take `rocket propellant` (hydrogen and oxygen out of
  water), which went round it. Mars's methalox still fills canisters. Fuel for the way home from Luna is taken along: the autopilot says how much.
- The derrick, the refinery and the diesel generator are on the guide's main path, before the smelter that wants 100 kW.
- The autopilot refuses Luna until a probe stands there (`server::ships::mapped`); other worlds, a creative pilot and flying by hand are not held.

### The rocket parts: batch machines, and parts by the hundred [0562, 2026-12-22]
The developer asked for a chain between the Electric age and the first rocket that a bigger factory pays off in, with cheap first
machines. Ten machines (blocks 2400-2437) and thirty items; the list, the costs and the open choices are in
`docs/plans/rocket-parts.md`. What holds:
- A batch machine takes 8 to 32 of a thing at once and draws 5 to 60 kW; it makes nothing a slower machine cannot, except
  duralumin (the induction furnace), graphite (the arc furnace) and the rocket's own parts.
- `[[furnace]] speed` (default 1, driven machines only) multiplies the work done a tick. The industrial assembler is 4.
- An engine core stands on hundreds of made parts, and a first press on under a quarter of its raw cost
  (`recipes::tests::a_rocket_engine_stands_on_hundreds_of_parts`).
- The Compute Box is dearer: 16 wafers a boule (64 before), 4 chips a wafer (16), five chips a memory, three memories
  a box. About 38 raw items instead of 7.
- Propellant is a canister of kerosene and liquid oxygen, carried as an item.
- The journal has a fourth age, `compute`.
- A belt brings a machine that mixes no more of one input than four makes' worth, as it does an assembler (`Furnace::wants_brought`): a chest of
  mostly iron no longer fills the belt so the coke behind it cannot come. Machines of one input, and works that take a bucket, are not bounded.
No save, protocol or map version changes: items are saved by name and the block numbers are new.

### Big power: generators that burn what is asked, and the reactor [0573, 2026-12-22]
The developer asked for the gaps between the Electric and the Space age to be filled; the list and the choices are in
`docs/plans/electric-to-space.md` (blocks 3000-3099). What holds:
- `[[furnace]] generates`: a furnace whose fire makes its `[[machine]]` dynamo's watts. It lights itself when its network asks, burns at
  the share asked (at least a tenth), and gives by its heat. `burns` names its only fuels.
- `[[fuel]] only` keeps a fuel to the furnaces named, `leaves` is the item left of one. A fuel that leaves something burns no oxygen.
- `[[machine]] steady`: a dynamo turned by nothing, always at its watts.
- A working reactor doses who stands in the open line to its front (`engine::radiation::reactor`); it needs a cooling loop, and past its
  heat it slows and stops. It never explodes.
No save, protocol or map version changes: the blocks and items are new.

### Digging by the shape, goods by the thousand, a switch that decides [0574, 2026-12-22]
Step 2 of `docs/plans/electric-to-space.md` (blocks 3028-3047). What holds:
- The quarry and the tunnel borer go over the cells of a fixed shape in order (`server::diggers`), skip what they cannot dig, and stop while the
  holder behind them is full. Their place in it is not saved: they look it over again.
- The bucket elevator's cells hold goods as chests do, so belts and chutes need no rule of their own for it (`server::goods`).
- A silo's things lie in the first of its chest slots, up to 8192 in one stack; the wire and the save hold it as a chest's.
- The automatic switch is two blocks, closed (a `wire`) and open (no machine), as the knife switch is; it is set with things, one for each stack.

### A switch stops what it is linked to (ADR 0665, 2026-12-24)
The developer: "Simple signals. A machine or belt stops when a chest is full, or a rocket leaves when its cargo is complete." Nothing to program, for one who never met Factorio's
circuits. What holds:
- No new block: the automatic switch has a page (`client::signals`) and links, made by right clicking the machines. While it is open, what it is linked to stands still
  (`server::signals`, `told_to_wait`); it is still a wire while closed. One rule: stop when full, go on at half; or the other way round, run once full, until empty.
- It counts up to 6 kinds, 1 to 16 stacks each; none: all the holder has room for. The kind with the least there decides.
- At most 22 links, each at most 64 m along any axis, on one cube face: a belt stopped stops all behind it. Fires, generators, lamps and lifts are no links.
- On a launch gantry the supply rocket or tanker stays until the cargo counted is complete and then leaves at once; belts bring only the stacks counted. With nothing counted it leaves
  as without a switch. The rocket's own parts and propellant are never counted, and links stop only once nothing else is lacking: one belt may bring both.
- A switch on nothing holds nothing. A link from a ship to what is not aboard ends as it lands.
- The settings lie in the chest slots under the switch, in stacks no player can have (`engine::signal::is_mark`, taken for text by `signs::is_text`), so saves and ships
  carry them (`signal::kept`, `signal::mapped`); robots' plans carry no settings yet, the blueprint system is to use the same two. No save version; an older switch's real stacks are read as counts. Protocol 0x7A_003A.
- Aboard a ship under way no switch is turned over and nothing asks one yet; `signal::held` is there for the machines of huge ships.
Rejected: numbers, comparisons and wires of their own colour (Factorio's circuits); a new sensor block (ids are short).
Open: the developer has not judged the words of the page, half as the mark to go on, or 64 m.

### Rails by wire [0575, 2026-12-22]
Step 4 of `docs/plans/electric-to-space.md` (blocks 3048-3055). The electric and the station rail are driven rails (`engine::rail::driven`), told apart
from the shaft's by `wired`; the server tells `rail::step` how fast each pulls a cart, or that it holds it (`server::carts`). A station's wait is not
saved: a load starts its 5 s again. No save, protocol or map version changes.

### Flying robots [0576, 2026-12-22]
- The developer, 2026-12-22: "robots like factorio with materials u find on mercury". All numbers below are taste defaults.
- A robot is an item in its station's slots until it is sent out; in the air it is no body: a flight is one word to the clients as it
  starts, and one comparison a tick on the server. 400 in the air cost 0.013 ms a tick (`robots_cost`, test build, a cloud machine).
- A station covers 32 m round it (Factorio's square is 25 m to its side), stations within 64 m join; 8 m/s, 8 items a trip, 800 m a charge,
  10 kW to charge from. Robots fly over what is in the way on an arc, through it if need be, and as fast without air.
- A request chest asks by samples in its top row: no new window. Work is handed out twice a second, the nearest free robot first.
- A plan is an item that keeps what was built between two corners. Not planned yet: cut pieces, the upper half of two-block things.
- What a fire, an impact or a melt takes in reach is built again by itself; what a player or a robot takes is not.
- A cargo robot's rotors take Mercury's `samarium-cobalt magnet`.
- Saved behind bit 15 of the save's flags, after the ships' tail: an older save loads with none.
- The developer, 2026-12-23, on the first film: the robots "a bit bigger and blockier" (about a metre in flight; their pick, after
  two rounds of four shapes, is a cube with two lit eyes and a rotor on each corner), and the ghosts, a plan's and a multiblock's, "more see trough": 40 % opaque, the nearest face alone, over the finished frame.
- Seen on the PC, 2026-12-23: robots of stations side by side flew as one long box, so each flies in one of six lanes by its number,
  1.5 m apart (`robots::lane`), and is back over the cell at its ends. At night a ghost lights itself, with a blue sheen (`ghost_lit`).

### A faster belt: the fast conveyor (ADR 0679, 2026-12-24)
Not the developer's call but Claude's, to be judged: the sweep that upgrades had no better belt to put down.
- One better belt, not a ladder of three: 4 m/s, 32 items a second on two lanes, twice the conveyor's (taste default). It costs 30 W, a
  conveyor and rubber, steel and a share of a motor each, so it comes with the Electric Age's rubber and pays where a line is full.
- **A sorter keeps the pace of the belt that feeds it**, round a corner too and through other sorters (sixteen at most); funnels are as quick as the belt under
  them. So a fast line needs no fast sorter, no fast funnel and only four block ids (435 to 438).
- The pace is a power level more on the block (`belt::quick`), so clients, saves and the wire hold nothing new.
- An item moves up to 0.2 m a tick there, near the gap between two items, so ends and gates act a tick ahead and a loader sets its item
  close behind the last one; else a fast belt brings 20 a second, not 32.
Alternatives rejected: a faster conveyor for all (nothing to work towards); a fast sorter and funnel of their own (12 ids, one more thing to
swap). Open: belts up a slope (underground belts: the belt tunnel, draft, 2026-12-26).

### A belt tunnel, so that lines cross (ADR 0714, 2026-12-26)
Not the developer's call but Claude's, to be judged. Two lines could not cross, nor one go under a wall, a pipe or a machine: a big factory's belts went a long way round.
- **One thing, two ends.** `belt tunnel` goes down as a way in along the look; the next one set within reach of a way in that still lacks its way out is that way out, whichever
  way one looks. Two block ids of four turns (439 to 446); both give the one item back.
- **Seven blocks between the ends at most** (`belt::REACH` 8; taste default), in a line, at one level, whatever stands between. A pair takes only the nearest: two tunnels in a line don't mix.
- **What is under the ground lies in the way in's own lanes**, which are as long as the tunnel: order, spacing, pace and room are those of as many belts in the open. So nothing is hidden from
  a save, a dug up end (its things wait for another, or fall out with the way in), or the hand that empties a belt. An item's told place holds whole cells for it; the save's layout is as it was.
- The ends touch for power (a span of no metres), so a line needs no second cable. 10 W an end, as a conveyor's, and the pace of the belt that feeds it, so no fast tunnel is needed.
- An end with no other end says so when looked at (`Why::NoEnd`), with what to do.
- Planned as a ghost it pairs with ghosts too, and a drawn row of it is a pair, as far apart as it was drawn (seven blocks between at most).
- It takes from behind alone: a belt from the side stops at it, and no funnel works through its lid.
Alternatives rejected: a bridge over the line (it blocks the way of who walks there, and a machine is higher than it); a ladder of tunnels by reach (ids, one more thing to swap).

### Blueprints: copy, books, ghosts of any block, upgrades (ADR 0678, 2026-12-24)
- The developer, 2026-12-24: "a super nice robust blueprint system like factorio so it's actually useable"; "add the blueprint book"; a
  ghost of a belt also when "there are no belts nearby"; upgrading old belts and machines in one sweep. The rest are taste defaults.
- **A blueprint is no item.** It is cells with what they are set to (`engine::blueprint`), kept by the client in `blueprints.txt`, for every
  world, and shared as a line of text (`TAB1`, deflated postcard in base 64, block names inside, so it outlives new ids). The robots' drawn
  plans stay as they are.
- **The server copies and lays out**, on the robots' plans (0576): the same ghosts, filled by hand or by robots; no robot is needed. It
  remembers beside them what a ghost is to be set to, which stand over an old block, lines to string, and each player's last 32 steps.
  Saved as a named part, "blueprints" (the steps are not).
- What is in the way stays, unless Shift is held; natural rock always stays, or robots would mine it for a plan. At most 128 blocks a side
  and 32,768 blocks, laid from within 64 m.
- **An upgrade is a plan over a standing block**: a robot (or a hand) swaps it in place, and what is in it and how it is set stays.
  `data/upgrades.toml` holds the ladders; a test asks that the better kind does all the plainer one does.
- Turning goes with the cube face's grid: a blueprint lies on one face of a world, never over its edge. On a slope what is in the ground
  is told as in the way. A mirrored sorter sends to its other side.
- Not copied: cut pieces, the upper half of two-block things (it comes with the lower).
- Keys: Ctrl with C, X, V, Z, Y, U as in any program and L for the window, only while not running (Ctrl is the sprint).

### The space elevator: the sink between spaceships and a Dyson swarm [0577, 2026-12-22]
The developer asked for a resource sink there; that sets one planet-scale build at this milestone, as 0301 left open. Which build it
is was not theirs yet. `data/elevator.toml` holds its numbers, `engine::tether` its physics, `server::elevator` its rules.
- **Real physics at the game's own sizes.** Terra is small and turns fast: her balance height is 30.7 km from the centre and
  lifting a kilogram there takes 66 kJ, so piano wire (2.8 GPa) at 1.72 times the needed strength holds the ribbon. The spools a stage takes come
  from that sum for the body it stands on (8 steel ingots each; a new world's Terra takes 165, 516, 681, 1361 and 2722 by stage, an older one half of that). Luna's hangs over the middle
  of her near side, through the point between her and Terra, and takes a fifth of it or less. Bodies that hardly turn, and gas, hold none.
- **The anchor** is a 7 x 7 x 3 multiblock within 10 degrees of the equator. Belts feed its hold through any wall; the bill of the
  next stage is built in as it arrives.
- **Five stages, each of use alone.** The first drops pods anywhere on its own body; from the second they are slung to other bodies
  with no fuel. Later ones send more, more often. Lifting takes its real energy by wire (0.2 to 6 MW at the most).
- **Pods are asked for, not aimed.** A `pod pad` keeps one of each thing put in it and is sent more of those. Each trip takes a `cargo pod`:
  a minute on the same body, 8 between a planet and its moons, 30 further.
- **The cabin** takes a rider to the balance height and back; one who leaves on the way is saved on the ground.
- A save keeps it behind flag bit 10, a new tail after the robots'; older saves load.
- **Drawn from the clock:** the server says what hangs, when a pod leaves and where the cabin is, once a second at the most
  (`ToClient::Tethers`); the client works out the rest.
- **Its look** ([number at merge, 2026-12-23], the developer's two reference pictures; it replaces the bare ribbon first drawn): a claw of four
  jointed orange arms on the anchor's corners holds a dark eight sided tower, 2.75 m thick, round the ribbon; collars and side cables every 12 m, lit
  drums and two booms at the claw's head. Each stage adds a ring station, bigger the higher it hangs, so all are seen from the ground; one more
  hangs where the cabin stops. Whole pieces are drawn within 144 m of the eye, plain ones past that. Looks only: the arms and the tower are not solid.
  Lamps along the arms, the tower and the rings show it at night (2026-12-23, [draft]): they glow by themselves and light nothing round them, so they
  cost no lamp and leave no hard line on the ground.
Open: pods falling to a pad are not drawn. What it is for: the shipyard entry below.

### Airships built of blocks (ADR 0612, 2026-12-23)
The developer likes how the Minecraft mod Create: Aeronautics does its balloon, and asked for one of our own after it. An airship is a
ship (0572): blocks joined to an `airship wheel`, one body in the air, blocks again where it lands. What it asks more is in `data/airships.toml`,
`engine::airship` and `server::airships`. It needs no launch pad, no count and has no autopilot.
- **The bag is any shape** of whole solid blocks, cloth being the light one (20 kg): a space closed at its top and sides over a `balloon burner`. A cell is inside when
  at least four of its five ways out (not down) meet a wall. A few holes leak (one in the top as three); holes over 8 % of its walls and it holds nothing.
  Cloth joins cloth corner to corner too, so a round bag's steps are one piece; everything else joins by its faces.
- **Hot air lifts 100 kg/m3 where real air lifts 0.3** (a taste default, put to the developer and not yet answered; one number to change). A plank block
  weighs 600 kg, so with the real figure a deck of twenty would need a balloon 44 m across. It thins with the air as real lift does. What a ship is
  made of wood now weighs as wood: it was taken for stone.
- **The pilot asks for up, down or neither**, never a heat: the burner holds the bag as hot as that takes, on wood, charcoal or coal. With no fuel or a
  torn bag it sinks at 5 m/s at most, under what hurts.
- **It goes with the wind of its height.** `airship propeller`s that look along its nose push and turn it, driven by an `airship engine` (coal, two each) or an
  electric motor off the batteries aboard. It stays level; nothing about where a part stands tips it.
- **Nobody at the wheel:** it hangs while someone is aboard and comes down when nobody is.
- **Hydrogen** (a `hydrogen valve` and tanks for the burner) lifts 130 kg/m3 and burns no fuel, but a burner or steam engine at work under it sets it alight: the gas is
  gone and a twentieth of the cloth.
- **When:** the first one just before the steam engine (plant fibre, copper, a campfire), propellers at the portable boiler. The 0510 balloon stays as it is.
- What it touches when it lands is remembered and stays behind when it leaves. Saved after the elevators' tail, flag bit 8.
Open: machines and fires aboard stand still in flight, as in every ship; a first airship built on a floor of a player's own takes that floor along.

### The space elevator is a shipyard in orbit (ADR 0616, 2026-12-23)
The developer: goods for the same planet hardly need it; it is "what u need to get started making huge spaceships or stations", and, asked, "yes, huge
ships stay in orbit". Pods between pads (0577) stay possible. `server::yard` holds the rules, `yard` in `data/elevator.toml` the lengths.
- **The yard** hangs at the balance height, 12 m from the ribbon: a rigid body that never moves, with a porch (desk, cabin door, store) and a berth 40 m wide,
  32 high and 64, 96, 128, 160 or 200 long by the stage. Its own blocks cannot be dug. It replaces the bare ring drawn there.
- **Its look** (the developer: "make the shipyard look pretty"): in the elevator's style, jointed orange arms along both sides of the berth with cranes going
  over it, a control tower, a hub on the elevator's tower with solar wings. Models the client places from the yard's frame (`client::yards`): nothing on
  the wire or in the save, nothing solid, clear of the berth and but for struts of the 7 m that are built on. The floor is titanium plates with striped lines.
- **The store** is a pod pad's chest: it keeps one of each thing and asks its elevator for more. Building in the yard takes from it before the pack.
  A thing too heavy for one trip goes up in parts, over as many trips' time.
- **Blocks are built on a body one cell at a time** (`ToClient::Cells`), as sending the whole of it took 344 kB at 90,000 blocks. Multiblocks form there.
- **A cockpit makes a ship** of all that touches it, however big: it is cut out of the yard and docks where it was built. Without one it stays, a station.
- **Too big to land** (over 4,096 blocks or 63 m): it circles, no lower than where the air ends (its orbit: the entry "Huge ships fly the orbits all ships fly"), and no autopilot brings it down. It goes back to its own yard,
  fills up from the store, and is set down as blocks to be changed. What its chests held is kept.
- Yards, and ships over 4,096 blocks or 64 m, have no contact points: they hold who walks on them and touch nothing else.
- A station is built up to 7 m round the frame, so that the yard's box always has room for the longest berth. Anchors stand 64 m apart, as their yards do not
  overlap then. Docked, a ship's life support takes a full oxygen tank out of the store; what a chest of a ship set down held goes there when it is used.
- Saved behind flag bit 6, a new tail; older saves load, and an elevator in one gets its yard at the first tick.
Rejected: ships built on the ground and lifted whole (the solver, and 0563's limits); a yard on the moving end past the balance height (it is flung outward).
Open: a small ship carried by a huge one, which is the way down to a world; a second frame; two huge ships meeting. (Robots that build from a plan: the entry below.)

### A yard's cranes build ships from plans (ADR 0626, 2026-12-24)
The developer: "bots going around and placing and transporting stuff" in the yard, and plans for whole ships (0614). `server::cranes` holds the rules, `cranes` in
`data/elevator.toml` the speed.
- **The same two plans as on the ground.** A building plan used on a cockpit over the berth draws its ship, up to 65,536 blocks (4,096 on the ground); a drawn plan used on the
  berth has the cranes build it. One plan at a time in a yard.
- **The place is found, not aimed:** across the middle, as near to where the player points as there is room, turned so that it fits, a row of cells free on both sides (what touches is one
  ship), and past the place of a ship that is out where that can be. Pointed at a ship of the same plan that stands there with blocks gone, it makes that one whole: a yard
  remembers its last 16 ships of plans, and nine in ten of the blocks there have to be the plan's.
- **Out of the yard's store**, from the lowest block up, 4 to 16 a second by the stage and one more for each builder robot lying in the store. The store asks the elevator by
  itself for what the plan takes and no more; nobody puts one of each thing in it for that. One of each kind that lay there before stays; other kinds take no new slots meanwhile.
- **A ship cannot be taken out while the cranes are at it**; they wait while a ship lies docked in their way, and never put a block in somebody.
- **What is drawn:** the ship still to come seen through (`ToClient::Slipway`, once, whole; then the cells as they are set), and robots with their loads, which are the client's own:
  the server moves none, so a yard at work costs no more than its cells.
- Saved behind flag bit 5, a new tail: which plan, where, how it is turned. What is left to build is worked out again.
- All drawn plans together hold 524,288 blocks (262,144 before), as eight of the biggest ships fill it.
Rejected: ghosts in the world's grid as on the ground (a yard's cells are its body's, not the grid's); real robots flying there (stations stand only in the grid, 0564, and 32
robots' flights a second would be sent for a look).
Open: the cranes drawn over the berth go on to and fro by the clock, not to the block they set.

### Small ships stand on huge ones (ADR 0628, 2026-12-24)
Huge ships stay in orbit (the developer, 2026-12-23), so without this their crew could not get down: the small ship had to fly to every world by itself, on its own tanks. `server::carried`.
- **A `docking clamp`** (id 3315) on the hull is the place, one ship each; any number, up to 32 looked at. Only a ship too big to land carries, only one that lands is carried.
- **Picked on the map like the station**, not flown by hand: `Goal::Host`, a third kind of goal, holds the last 14 bits of the huge ship's body number, over the bodies' and under the station's.
  The autopilot's ways to the station serve here too, with a place that moves.
- **Held, not simulated:** a ship on a clamp has no flight of its own. Each tick it is put where the huge one is, cells in line, nose to nose, so it cannot shake loose at any speed or in a
  crossing. It weighs nothing for the huge one's engines, and passes through what is there on its last metres.
- **Fuel** comes out of the huge ship's tanks for the same kind of engines, down to a quarter, then out of its chests: one tanker fills the fleet.
- **It leaves by a jump or by picking another goal**, never between two worlds: one on its way off as the huge ship sets out comes down again and stays, its goal dropped. While that ship is on its way its own
  tanks fill nobody. Who stands on the small ship is taken along by that one alone.
- Saved behind flag bit 2, a new tail; the wire changes with the goal's new code only.
Rejected: a hangar inside the hull (a door 6 m wide to fly through by hand, and blocks round a moving ship to hit); one body made of the two (65,000 cells copied at each landing).

### Metal chests, a dev generator, and one name a transformer (ADR 0636, 2026-12-23)
- `copper chest`, `iron chest` and `steel chest` (ids 3510 to 3512, 8 plates round a wooden one) hold 18 slots as the wooden chest does: `CHEST_SLOTS` is one number for every
  chest, belt and save. They differ in that they do not burn. Open: more room for the dearer ones.
- `dev generator` (3513): 10 MW steady, in creative and by `/give` only; no recipe.
- `transformer` is now `pole transformer` (`was` keeps saves and commands): beside the `grid transformer` nobody could tell which was which.

### The yard's frame is solid (ADR 0659, 2026-12-24)
The arms, gangways, tower, hub, braces and wings round a yard were pictures one walked through. `engine::yardframe`.
- **The painted boxes are the walls:** the same `data/models/yard *.toml` that are drawn, turned as they are drawn, so what is seen is what is met and no second list has to be kept.
- **Boots hold to it:** within 4 m over a part, or beside one, down is the yard's floor at full weight, and there is air for the suit. Nobody on it is drawn back to the yard.
- **Walking into a part climbs it**, as a ladder does, and an edge overhead is gone round. No ladders had to be painted, and nobody is stuck under an arm.
- Only players meet it, and not one aboard a ship: ships pass through and take their passengers along, as dropped things and robots do; blocks may be set in it, and what moves by the clock (cranes, trolleys, the elevator's ring stations) is not solid.
Rejected: blocks for the frame (some hundred thousand more in the yard's body, and none of its slanted arms); physics bodies (they would have to be held in orbit, and hit ships as they leave).

### Huge ships fly the orbits all ships fly (ADR 0662, 2026-12-24)
A ship too big to land kept 10 km up over a world with air and no air braked it there, from before the air had an end. The air ends at 1,500 m now, so it needs no rules of its own.
- **It goes round as low as any ship:** the autopilot ends its way 3,000 m up, as a small ship's; by hand it goes as low as 1,500 m, engines off, for as long as it likes. Too slow, it falls.
- **With nobody at the helm the computer catches a fall:** it brings the ship to a path that stays 150 m or more over the air, on its own propellant, then shuts the engines off. A small
  ship lands by itself then; this one cannot. It pushes sideways first and lets the air's end bear the ship, so engines that push less than the ship weighs do too.
- **The end of the air is its floor** and those aboard are told. Without propellant it lies there; it does not crash. *Shortcut:* breaking up a hull of 65,000 blocks and its crater wait for a cheaper way.
- Over a small moon close to its planet (Phobos) the ring stays lower, as that moon holds nothing further out.
Rejected: a decaying orbit in thin air (nobody could leave a ship in orbit, which is what the developer chose for them).

### Diving into the gas planets in a craft made stronger (ADR 0671, 2026-12-24)
The developer chose how a survival player reaches the layers under the gas planets' clouds: "A diving craft you make stronger", Europa's craft with a tougher hull per layer, each from another world's metal,
Uranus's black ice as the last dive. `engine::depths` (`fly`, `press`), `server::rovers`, `deep::Gift`.
- **Three more kinds**, each built round the one before: iridium (Callisto) 0.95 million bar, samarium-cobalt magnets with superconducting tape (Mercury, Luna) 2.4 million, diamond every bottom. Nacre
  holds 5,000 bar. So on all four planets a hull ends where a layer does (a test). They creak 250 m before that and are crushed some 5 s past it. Which metal opens what is Claude's choice.
- **The server moves a craft in a gas planet**, from its driver's keys (`Order::Steer`). The air carries it at some 400 m/s: a place told by a client would be 20 m old, and never beside its ship. So the
  driver sees it a tick behind, as it sees its ship. In a sea the driver's client moves it as before.
- **It hangs on a ship** it is let go from or got out of within 9 m of, outside, and is got into from 14 m, through the hull too: no ship needs a hole of 3 by 3. Its riders stand up in the ship's air. The
  ship fills its battery. *Shortcut:* that takes no fuel.
- **Faster there** than in the sea, 35 m/s down and 25 ahead, and a metre costs a tenth of the battery: the core is 12 km down.
- **A layer or a bed may give something** (`gives` in data/bodies.toml): diamonds in the rain, `black ice` off the bed, one every 6 and 8 s into the crate of a craft with somebody in it. Black ice has no
  use yet: how antimatter is made is the developer's to decide.
- **Who left the server deep down** sits in the nearest free craft in that planet again when back, or in the one beside it in a sea.
Rejected: a door for craft in the ship's hull (every ship would need one); the craft lost for good when its rider dies of the ship drifting off (it hangs instead).

### Europa's living sea: craft that dive, vents, and one thing nobody sees (ADR 0670, 2026-12-24)
The developer asked for more to do on Europa and approved the list: a diving craft and pressure, an underwater base at a hot vent, life on Europa ("the small life you can see quite a lot, and then a huge
thing hidden in the shadows you never see"), and holes that close. She stays optional; her reward is the strongest hulls. `engine::depths`, `server::europa`, `client::ocean`.
- **A craft that dives is a rover of another kind** (`rover::KINDS`): the same item, seats, crate, battery, driver's client and save, with its own step. Saves name kinds by item (`CRAFTS_BIT`), so a
  row may move. Three hulls: steel 40 m, titanium 80, nacre any depth. Past its depth it creaks, then is crushed with who is in it, in 2 to 10 s.
- **A metre of that sea presses 0.8 bar**, as eighty of the real one do: the sea is 170 m deep here. A space suit's 20 bar are 25 m, so every hall that was open before stays open on foot.
- **Trenches** (`caves::Shape::Abyss`): a drop in the floor of a hall of their own, two ledges at some 50 and 70 m (the second has the shells a titanium hull reaches), and past
  their edge a chasm: domes 85 to 115 m wide and 80 to 130 high whose floors fall away in cliffs to 170 m. Generation 40, new worlds only. The first trenches (30 to 50 m wide, 118 deep) read as
  tunnels: the developer missed "a impressive dark world".
- **It is dark there, and what shines is seen from afar**: next to no light of the water's own (`ocean::LIGHT`), clear water (`FOG`), and light drawn in the water itself (post.wgsl `sea_glow`): a
  diving craft's searchlight and a lamp held in the hand are beams that light what they fall on (`sea_lit`, no shadows), jellies and vents have a glow round them. Great jellies hang up to 120 m off,
  so one sees how far it goes. A drone grows with depth; the hull one sits in groans near its limit, any hull below 70 m.
- **What grows on the vents is clutter** (`grotto`, `wet`, `under`, `rooted`), so nothing is stored or stepped. Pearl shells need 45 m of depth and give nacre again each year.
- **A `vent turbine`** makes 300 kW within 2 blocks of a vent, shared. **A room** an air unit keeps is pumped dry, 4 blocks of water a second.
- **Holes close** where an icequake shakes over 0.15: dug cells above the sea fill from their walls, 12 in 100 a second. A solid block within 2 cells holds them open, and none closes within 3 m of a
  player or craft. A craft that leans on the ice melts three by three over it, so nobody is shut in.
- **The life is drawn by each client alone**, from place and clock: nothing on the wire, nothing can be hurt. The large one passes 26 m off at the nearest, some once in five minutes below 34 m, once the
  small lights near it have gone out. It harms nothing and no text names it.
- **Nacre hull** (id 3642, vent turbine 3641): a ship's wall no meteoroid goes through.
Rejected: a creature the server steps (it would be met, fought and seen, which is what the developer did not want); pressure that wears a hull down for good (repairs far from home, no choice in it).

### Shorter waits, one flying bag, no needed washer (ADR 0684, 2026-12-24)
The developer's calls, from a list of what felt slow or double in the game ("Do all 4"):
- Firing, smelting and casting in a fire (58 rows of `data/recipes.toml`: moulds, charcoal, copper, tin, iron, lead, gold gravel, glass, coke, steel, bronze,
  solder, every cast, crushed ores and concentrates) take half the seconds they did, so half the fuel; an electric furnace, which runs the same rows, gains as much. Food, porcelain and what machines make are as they were.
- The hydrogen balloon has no recipe and no journal page: an airship does the same and steers, on hydrogen too (`hydrogen valve`). The block, its flight and its
  saves stay, so a world that holds one keeps it working; `/give balloon` still gives one.
- The ore washer is off the main path. `alumina` is made in the chemical reactor as well (2 crushed bauxite to 3 at 160 C, 15 s); the washer's own row stays for
  worlds that leach in one. The battery's page points on to aluminium.

### Decoration by age (ADR 0712, 2026-12-26)
The developer's call: "more deocration depending on tech level". Five sets of 12 to 16 blocks (ids 1800 to 2299 set aside, 100 an age): camp, steam, electric, compute and space. Each
set has walls or floors, a seat, a light and things that stand or move, listed in `docs/playing.md`.
- **The age is in the recipe, not in a lock**: each takes something its age makes (red bricks and the checkered floor alone go by their look), so a base shows how far its players are. Nothing is hidden before.
- **Looks only**: `decor = true`, so no journal page (0419). No power, no wire, no upkeep; a light burns as a lamp does with nothing connected. A decoration that needs a wire is one
  nobody hangs, and the lamps that do take power stay the better ones for a hall.
- **Drawn by one tool**, `tools/decor-models.py`: 49 models and 16 wall textures, from numbers. A model or texture belongs to that tool; change it there.
- Left out, as they tell the story and the developer keeps that: paintings, trophies, anything of the Monolith or the Indigenti.
- The compute and space sets weigh 150 kg a cubic metre as a ship's hull does, so they can furnish a ship; `metal` stays under 0.5, so none is a lightning conductor or a radiation shield.
Rejected: power for the electric and later lamps (above); one set in five colours (it would not show the age).
Open: whether the sets are the right size, and their prices, judged in play.

### A shorter way from the elevator to fusion (ADR 0703, 2026-12-25)
The developer's calls, on a list of what a played and calculated run to the fusion engine showed (`crates/engine/examples/pace.rs`):
- **The elevator's ribbon costs the planned 43,000 steel ingots** on a new world's Terra. The sum of 0577 is of real physics, so an 8 km Terra had made it 99,000. The wire
  is stronger now (2.8 GPa, `strength`) and `safety` is the number that sets the price; `tether::the_whole_ribbon_takes_the_steel_of_the_plan` holds it.
- **A water bucket fills an empty tank** in any fire, as a block of ice does: the nearest ice lay 3.6 and 5.5 km off in two worlds. A full bucket is a cubic metre of water,
  which the check of a work's mass now counts.
- **A ship sets out for Jupiter with 500 blocks or more** (`Far::blocks` in data/ships.toml), besides being too big to land: one small engine under a hundred tanks did it.
  Size is asked on the way out alone, so a ship that lost blocks out there comes home. The number is Claude's.
- **Aluminium takes half the time** (120 s a batch). The ship of 500 blocks waits less for its smelter than the small one did.
- **A fusion engine core takes half as many** drive cores, nozzles and injectors. Its last two steps take some 6 to 10 hours, not 10 to 17; the engine comes at 34 to 51 hours
  of work without the flights, not 40 to 62.
Kept: Luna's night of eight to nine hours. Replaces: 0700's five times the work, 0577's spool counts, 0521's 240 s.

### Belts take the containers a machine gives back (ADR 0742, 2026-12-26)
A work that hands its tank or bucket back (titanium out of ilmenite, water split, crude distilled) left it in its input slot, where only a hand took it: a belt fed such a
machine once and never again. A belt, funnel or chute out of the machine now takes it with what was made. Not when that container feeds another work of the same
machine: then it may just have been brought.

### A shredder for what nobody wants (ADR 0734, 2026-12-26)
The developer asked for more fixes. A column gives naphtha and diesel together, an electrolyser titanium and iron: with one chest full the machine stood still, and the only way out was to carry it off by hand.
- **A shredder destroys what a belt, a funnel or a chute brings it**, while it has power (500 W). Nothing goes in by hand, and it pulls nothing out of a chest, so nothing is lost by a wrong click. A switch stops it, as any machine.
- **At the left of a sorter that is set to nothing it gets only the surplus**: the holder at the line's end must refuse what waits there. A line that stands for power, for a gap or at a slower belt loses nothing. Where the end is not one holder (a second sorter), it counts as full after 3 s with nothing going on. The chest at the end fills first, and there is no new setting to learn. A sorter set to an item sends it all of that.
- What it took counts as used in the Factory view, and is booked as `shredded` so that matter still adds up.
Rejected: burning it (no fire where there is no oxygen); giving some of it back (that would be a second by-product); a chest that throws away what is over (it would do so unseen).
Open: how it looks and sounds (it has the crusher's sound), its power and its price, judged in play.
