# Rendering and lighting

The ray-traced light model, the sky's mechanics as the renderer uses them, block and held light, cutout blocks,
glass, painted box models, body shadows, and the sky, shadow and hand fixes. What holds today. Numbers in brackets are
the ADRs (`archive/NNNN-*.md`) a decision came from; INDEX.md lists every number. Chunk choice and the mesher's
rules are in `streaming-and-meshing.md`; the orbits' current numbers are in `bodies-and-orbits.md`; clouds, weather
and water are in `sky-weather-and-water.md`.

## The developer's calls

- The game requires a GPU with hardware ray queries (Vulkan, wgpu `EXPERIMENTAL_RAY_QUERY`); no fallback path; the
  client refuses to start without it and says why (2026-11-10) [0022].
- Ray-traced light with the sun the only big source, and the sun a real sphere; moonlight is sunlight bounced off a
  moon that orbits (phases, lights the ground from where it is); eclipses are real blockage with a different share of
  totality at each place; reflections on metal; later telescopes; smooth coloured block light; soft but fairly sharp
  shadows [0022].
- The inertial frame is centred on the sun, so later planets and the sun have a place [0022].
- Block light is traced, not flooded: light does not creep around corners (2026-11-10) [0022].
- Bounce light is traced per pixel: light reflects and goes around corners (2026-11-10) [0022].
- Lamps get about twice the reach; Luna keeps its true orbit, so a moonless night should be rich rather than empty
  [0072].
- Snap the light to the block texture's texels, no grain (bug 2026-11-14_01-59-35) [0108, supersedes the dither of
  0098 and 0072; stays here as the developer's call].
- Lamps side by side glow as one surface, frame on the outer edge only (2026-11-13) [0085].
- Fast leaves draw open holes (2026-11-13) [0088].
- Tinted see-through glass [0081].
- Add torches; a held torch gives light; add body shadow (2026-11-14) [0117, 0119].
- The block in hand should look like the placed block; a held light source should give light (F9 2026-11-13) [0098].
- Taste calls made by default, open to the developer: the held lamp is as strong as the placed one [0098]; the
  sun-set fade is 7 degrees wide [0038, the developer answered "the sun dimming is fine"].
- No seams: the cracks' lines along rock edges and the bedding grooves across rock faces are not drawn
  (F9 2026-11-26_14-47-28, "remove the seams feature") [0233]. Hafted tools are held with the head ahead
  (F9 2026-11-26_15-03-34) [0233].
- The star drift when flying is left physical (13.5 degrees a second at 1 km/s); a damping setting would be a fake
  [0072].

## The sky as the renderer sees it (`engine::sky`)

Circular orbits on rails, pure functions of the world's time, the same on every machine [0022].
- World time is `tick / 20 Hz` seconds since the world was made. The save keeps the tick; clients get it from the
  server [0022].
- The inertial frame is centred on the sun; the ecliptic is its xy plane; the planet's spin axis is its body +z (now
  leaning by the tilt, see bodies-and-orbits.md). A body's pose maps its own frame to the inertial one [0022].
- The sun is a sphere at the origin, 4.6 km in radius (0.53 degrees across from the planet) [0022]. The planet
  circles it 1000 km out once a year (about 194 m/s) and spins about its body z axis; the spawn lies on the equator;
  a world starts at 9 am there [0022].
- The moon is tidally locked, inclined to the ecliptic, with a synodic month that is not a whole number of months
  per year, so new moons meet eclipse seasons at different places (current constants: `sky.rs` `MONTH`, `YEAR`,
  `INCLINATION`, `PERIOD`, `SUN_UNDER_MOON`) [0022, constants amended 0041, 0055].
- A position is in a frame: a body's own (its grid) or the inertial one. A player near a body (within its sphere of
  influence, with hysteresis) is in that body's frame and physics works against that body only. Players stand on the
  planet as on a merry-go-round: no Coriolis or centrifugal force [0022].
- Leaving a body: the server converts position and velocity through the inertial frame including the body's motion;
  in deep space you fly inertially relative to the sun [0022].
- Rendering: every body and the camera get a pose for the frame's time; the per-body uniform has a rotation next to
  its camera offset; other players are shown converted into the viewer's frame [0022].
- The star field is fixed in the inertial frame and turns with `world.pose(frame, time).rot`, the planet's real spin.
  The client's clock eases toward the server's over 0.3 s. Drift in flight is physical: the spin turns the sky 0.2
  degrees a second at 1x; travel at 328 m/s round the 4245 m planet tilts the horizon 4.4 degrees a second, at 1 km/s
  13.5 [0072].
- Stars: a galaxy band twice as bright and a little bluer on moonless nights, faint stars a little brighter, and a
  layer of a few dozen bright stars with a wider glow (`stars()` in `shader.wgsl`) [0072].

## The ray-traced light

- **Acceleration structures** (`crates/client/src/rt.rs`): one BLAS per chunk mesh, built from its quads expanded on
  the GPU (`expand`), at most 2^17 quads a frame. Quads are grown by 0.01 cell instead of splitting T-junctions. The
  TLAS is rebuilt in the camera's frame, instance mask `1 << body`. A surface traces only its own body's terrain;
  other bodies block light as analytic spheres [0022].
- The terrain stays rasterised; its fragment shader traces the light. The streamer lists the chunks it culls as
  hidden, so terrain out of view still casts shadows [0022].
- **Direct sun** is the share of the sun's disc the other spheres leave (the eclipse), times what the own body's
  sphere leaves (its horizon, for terrain past the streamed range), times shadow rays to the sun's disc [0022].
- **Moonlight** is `MOON_LIGHT` (bluish, a quarter of the sun's direct light at full moon) times the phase seen from
  the planet, less the share of the sun the planet hides from it (`Sky::covered`, a lunar eclipse). It is traced only
  where the day factor is under a half, and fades in as `day` goes from 0.5 to 0.3 [0022, 0038 C].
- **Sky light and colour** fade with the sun's height over the local horizon (twilight from -0.2 to 0.15). Night
  ambient is near black until block light comes. A body without a sea has no air: its sky is black [0022].
- **Sunset fade:** `sunset()` fades the sun's direct light from 7 degrees over the horizon to 1.7 below, on bodies
  with a sea (as `sky_light` decides air); Luna's airless edge stays hard. Two smoothsteps per lit pixel [0038 C].
- **Light's colour on other bodies:** a body other than the camera's is lit by white sunlight (`sun_on`; the camera's
  body index rides in `sun_col.w`). In an eclipse what a body with air hides of the sun returns as `COPPER` (0.23,
  0.07, 0.02) along the sunlight's own ray, so the whole moon glows evenly copper red [0037, also bodies-and-orbits].
- The sky pass draws the sun as a 0.53 degree disc with limb darkening and a glow; the moon passing in front is
  terrain, so an eclipse on screen needs nothing special [0022].
- Light over 0.8 rolls off (`shoulder`) instead of clipping [0022].
- **Metal:** `metal` 0..1 in the block data. A metal pixel traces one reflection ray, finds the quad it hit through
  the TLAS instance's custom index (the chunk table entry with its quad offset), shades it with the same light (flat
  colour, no texels), or the sky on a miss. Fresnel, tinted by the block's colour, with a glint of the sun. No
  roughness [0022].
- **Ambient occlusion** per corner in the mesher (see streaming-and-meshing.md); half strength on the bounce [0022].
- **Bounce light**, traced per pixel [0022]:
  - The terrain pass writes a G-buffer (direct light, albedo with the body, normal plus distance f32).
  - `gi_trace` sends one cosine-weighted ray per 2x2 pixels. What it hits is lit by the same `light` plus a flat 35 %
    second bounce; a miss sees the sky's light (blue by day on a body with air, black on the moon). A lamp's face adds
    nothing (its light is already direct).
  - `post.wgsl` `temporal` adds each sample to the pixel's history, found where the point was last frame and checked
    by normal and distance. A history holds 24 frames while moving; a still shot averages without limit. A change of
    frame or a jump of 20 m drops it (`Gi::drop_history`). Then four edge-aware 3x3 a-trous passes (1, 2, 4, 8 px apart)
    weighted by normal, plane distance and brightness. The composite adds albedo times that to the direct light; then
    water and overlays.
  - Known limits: no bounce on water; one traced bounce, the rest flat; ghosting where something moves fast against a
    still background.
- **Budget:** the whole lighting pass is at most 3 ms at 1080p on the dev PC; its benchmark row is in the `small`
  series [0022].
- **Debug:** `place=di:dj:dl:block,...` sets blocks around a stand point for shots [0022].

### Direct light snapped to texels [0108 amends 0098 and 0072]
(owned by 0108; stated here because 0098 and 0072 describe the dither it replaced)
- `terrain_lit` takes its direct light at `lit_at`, the middle of its painting's texel; sun and lamp shadows use 2 rays,
  4 in a penumbra, no random numbers (`sun_seen`, `lamp_seen`; the sharp-shadow setting keeps one ray to the sun's
  middle). The moon is one ray to its middle. `direct_smooth` (post.wgsl, ADR 0098) stays [0108].

### Grain and the direct-light filter [0098]
- `post.wgsl` `direct_smooth` smooths the direct light's light, without its albedo, over the 3x3 around each pixel
  where the neighbours lie on the same surface (`edge_w` as the bounce), albedo put back. Pixels of glowing blocks
  (albedo 0) and grazing metal keep their own light and count for nothing in a neighbour's. The 3x3 also smooths lamps'
  soft shadows and a metal's glint over three pixels; a penumbra wider than the filter's reach is dithered within it
  (the way on: a separate sun-visibility target, or a wider smoothing) [0098].

## Block light

- Each block with `light` in `data/blocks.toml` is a coloured point light, traced (the 64 nearest lamps from edits
  within 48 m `LAMP_REACH`, gathered per frame; a grid with 8 m cells, `gpu.rs lamp_grid`). Each pixel traces rays to
  the 3 lamps strongest there (`LAMP_RAYS` 3); the rest take those rays' mean visibility [0022, 0072].
- **Reach and curve:** `LAMP_R` is 24 m (`gpu.rs` and `shader_light.wgsl`, kept equal); falloff `2 / (1 + 0.1 d^2)`
  faded to nothing at 24 m (about 1.0 at 3 m, 0.38 at 6 m, 0.12 at 10 m). Coloured lamps follow the same curve; caves
  stay dark beyond 24 m [0072].
- **Lamp aim:** `lamp_target` aims each ray at a point of the lamp's sides that the surface can see, inset 5 cm, so a
  lamp is a 1 m light and its shadows are soft. It works in the grid's own coordinates (0037, warp 0131); the jitter
  keeps ADR 0037's guarantees (a floor, a wall and a corner point next to a lamp). Since 0108 the rays are fixed
  points, not random [0072, 0108].
- The lamp grid's cells went 4 to 8 m so a lamp still sits in at most 7 cells along each axis (`LAMP_GRID_LEN`): grid
  memory and per-frame CPU unchanged; the shader sees about 8 times as many lamps a pixel but still traces at most 3
  rays. Stretching the old curve 2x was tried first and washed a lamp's neighbours out by day (three blue lamps
  turned grass and dirt mint white); the chosen curve is as bright as before within 3 m (about 1.0 at 3 m, was 0.81)
  and glows to 20 m [0072].
- Bug reports of the round: "small white dots between the grass blocks" was the 1440p outline gap fixed in ADR 0041
  (nothing to change); "glitched texture" did not reproduce (an old-noise-land save, other time of day; the long
  dark patches are a 7-degree sun's shadows) [0072].
- Same-height blocks still cast soft lamp shadows (physically right; a non-directional "fill" would leak light through
  walls) [0072].
- Blocks that give light show their own colour, unlit. New rows: copper (metal 0.6), a warm lamp and a blue lamp
  [0022].
- **Joined lamps** [0085]: `joins = true` rows (lamp, blue lamp) glow as one surface, the frame on the outer edge only. In
  `shader.wgsl` `texel_a`, before anything else and in the face's u, v before the per-face turning; how since
  2026-12-23: the next entry. The `lamp` painting: a two-texel frame (dark outside, shade inside; at 32 px a metre four) round
  an even glow of lit and light patches with no core, four variants. Mesher side: streaming-and-meshing.md.

### Casings join into one surface (ADR 0631, 2026-12-23)
The developer: "give all casings connected textures". The casings multiblock machines are built from, the walls they form, and
the ship's plates (28 rows) have `joins = true`: a wall of one kind reads as one plate, its riveted frame round the outside only.
A kind joins its own id alone, so two machines side by side, or a machine and loose casings, keep an edge between them; so does a
part with a model of its own (an interface, a valve) in a wall.
- `rim` (1/32 m, 1..8, 4 when left out): how wide the painted frame is. Over a joined side's frame `join_texel` draws out the texel
  just inside it; with `grain = true` it mirrors what is inside, for a painting of grain and rivets, which would smear.
- An inner corner (two sides joined, the diagonal open) has the two frames mitred, lamps too: four bits more in the quad.
- A coarse level's quads carry no sides; the shader draws a joining block there with no frame at all.
- A flying body's cubes know their joined sides (`rigid::met`), so a ship's walls look in flight as on its pad; a notch or a
  step in the hull loses its inner corner's frame there (six bits a block, where the mesher has eight a face).
- The tower slat's painting is moved down four texels, so a slat, not a gap, crosses the block's edge.
Alternatives rejected: 47 painted tiles a kind (28 paintings by hand each); a joined model a block, as the fuel tanks (a pose a
block a frame, where casings stand by the hundred).
Not joined: blocks drawn by a model (column section, driver coil), the air intake (a round grille a block), plain metal blocks.

## Held light and the torch [0117, 0098]

- A held block whose row gives light adds one lamp to the frame's lamps (`gpu::held_lamp`), 0.4 m ahead of the eye and
  0.3 m under it, in the row's light colour, through `cap_lamps` (it counts against the Lamps setting). Only while the
  hand is drawn (not with the inventory, a menu, the hammer or the bucket); out for a `flame` under water. In the
  inertial frame (between bodies) there is none [0098, 0117].
- Other players' held lit items are lamps at their hands (`gpu::others_lamps`) from the roster: `net::Player::hand: u16`
  (the held item, 0 none), in `ToClient::Players` (sent once a second and on a roster change; a change of the item in
  hand sends the roster in that tick, `Client::sent_hand`). It is in no recording, save or hash. Shortcut: another
  player's light follows the roster's 1 Hz [0117].
- **Torch** (block id 57): not solid, `see = "cutout"`, `loose`, stack 64, `model = "torch"`, `light = [0.62, 0.36,
  0.14]`, and two new row keys: `hangs` (needs a floor or a wall: placed only there, dropped as itself when it goes;
  refused by name on a solid or falling row) and `flame` (out under water, held or placed). `data/models/torch.toml` +
  `.png`: a 6 cm stick, 47 cm, a charred head bound in cord, 19 cm; `item = 0.6`; a point `flame` and a state `placed`
  playing the "torch flame" row of `data/effects.toml` (the fire's gradient, a tenth of its size, glow 1). No recipe
  yet: `/give torch` and creative's lamps tab [0117].
- **Which way a wall torch leans** is derived, not stored: `fall::held_from` (the floor first, then the first solid
  side in the fixed `SIDES` order). The server's placing rule and the client's drawing read the same function; nothing
  new is saved or sent. A torch on a floor beside a wall stands upright; digging its wall can turn it to its next
  wall. `models::hang` leans a wall torch 12 degrees out, a sconce, with its foot against the wall (30 degrees until 2026-11-25: it read as crooked, bug 2026-11-25_20-03-31) [0117].
- Placing in water is refused (one clause in the server's `edit`). The tick drops each unheld one as a pile of one,
  counted in `item_made` (`fall::unheld`). A block entering a hanging block's cell (sand, a sliding pile) notes it in
  `Falls::knocked` and the server drops it as one torch (`knock_off`); a flame that water covers pops off the same way
  (checked when water moved and once a second; shortcut: every placed model is looked at) [0117].
- `edit::aim` stops at a block drawn as a model (solid or not), by its cell: the outline is the cell's. A survival dig
  of a block with no dig time goes at the click [0117].
- **One light:** a placed block that gives light is its own lamp; the effects its model's state starts glow with no lamp
  of their own (`Fx::unlit`). A torch is one light placed or held [0117].
- **Hand cubes** [0098]: the texture watcher keeps each painted block's top and side (first variant) beside the means;
  `hud::cube` draws them texel for texel when large (the block in hand, 16 x 16) and as 8 x 8 means when small (hotbar,
  inventory, "looking at"). Cutout paintings' empty pixels count for nothing (an all-empty texel keeps the tone); fine
  faces keep their tones. Cubes show summer's paint only.
- Cost of a torch: a torch's light costs more than a lamp block's for the same count (a lamp block's faces take no light
  and hide the ground under them). The row is in `docs/perf-debt.md`; the idea is a reach per lamp [0117].

## Body shadows [0119]

Players' bodies are shadow proxies in the traced scene (`crates/client/src/proxy.rs`).
- Shape: each part of `ape.toml` at rest as a box, scaled to the player's height (`phys::HEIGHT`), feet on the floor,
  front +z; a plain box until the ape has loaded. One BLAS, built again when the ape's file changes. Limbs do not
  move in the shadow.
- Instances: this client's own player first (in `run=play`, under the drawn eye), then the roster's players within 64 m
  of the camera, 64 at most, each at its feet turned to its look, after the chunks in the TLAS (`PROXY_INST + k`, mask
  `16 << body`).
- Seen only by shadow rays and lamp rays (`shader.wgsl`); never by the camera, the look's aim or the bounce.
- A held lamp's rays pass through its holder's own body (the lamp's `col.w` carries the holder's place plus one); the
  bare arm and the held item pass through the camera's own body. Other players' bodies shade a held light.
- Players only; animals cast none (each kind would need its own BLAS). No wire, save or server change.
- Cost: about 0.3 ms frame-thread time and 0.19 ms GPU a frame while any body in view moves, because the TLAS is built
  again each such frame (`rt.rs`, `shortcut:`; in `docs/perf-debt.md`). The own body turns with the look, so a mouse
  move while standing still rebuilds the whole TLAS: paid nearly every frame in play. Idea: snap the yaw or the place
  before comparing.
- Open: water and particles inside the own torso's box may send sun and lamp rays out through its inside faces (a dark
  rectangle at a swimmer's waterline: suspected, not seen); the death screen keeps the body's shadow; other players'
  shadows step at the roster's 1 Hz.

## Cutout blocks (leaves, shrub, reed) [0068, 0069, 0088]

- **Data:** `see = "cutout"` (`blocks::See`) on a block row. A cutout painting's pixels have alpha 0 or 255, nothing
  between (`textures::decode(bytes, see)` names a refused pixel); an opaque block's file with a not-opaque pixel is
  refused. A face's mean colour leaves its empty pixels out [0069].
- **Pattern** `leaves` (11): leafy texels and holes of `size` texels, `amount` of them, hashed by the texel's place on
  the face's plane (shader `leaf_hole`, Studio `pattern::hole`), so the two coplanar faces between neighbouring leaf
  blocks agree. On an opaque block, with flat colours, or where rays read it, a hole is the block's colour x 0.6; with
  flat colours there are no holes in drawing or rays [0069].
- **Drawing:** cutout quads draw in a pipeline of their own after the opaque terrain (`fs_cut` discards an empty texel;
  opaque terrain keeps early depth). Fast leaves draw level 0's `cut` quads through `fs_cut` too, with open holes; they
  are the BLAS's non-opaque geometry only with fancy leaves. Coarse levels draw a cutout block in its one colour [0069,
  0088]. (Later, 0090 draws cutout depth first with `Equal` for the G-buffer; see plants-and-creatures.md / flora.)
- **Light (candidate loop):** with fancy leaves each chunk's BLAS has two geometries: opaque quads flagged OPAQUE and
  cutout quads not. `trace` in `shader_light.wgsl` runs the candidate loop and confirms a candidate unless its texel is
  empty (`hit_empty`, reading the texel on the ungrown corners with the same barycentrics, summer's look). Sun, moon,
  lamp, bounce and reflection rays all go through it. `Chunk.opq` maps a hit in the second geometry to its quad. Glass
  joins it [0068, 0069].
- **Setting** Graphics, **Leaves**: `fast` (the default) or `fancy` (`settings.rs`); `leaves=fancy|fast` on a run
  overrides; a change remeshes level 0 while old meshes stay drawn. Fancy was meant to be the default (0068) but
  misses ADR 0004's p99 on the forest fly-through (p99 6.3-12.5 ms against 8.3 in most runs; the cause is the
  non-opaque BLAS geometry, not the drawing) [0069].
- **Fast leaves' shadow:** fast leaves are opaque to rays, so they cast a whole block's shadow, also a bare crown
  (since 0090 light through twigs is answered separately) [0088]. Through a hole one sees through the whole crown (no
  inner faces, back faces culled). A mirror or bounce ray that hits a fast leaf still shades an empty texel as the dark
  fill [0088].
- Rays read a leaf texel's summer look; between two painted leaf blocks the two faces' holes differ and light needs a
  hole in both (painted cutout faces are not mirrored across a shared plane) [0069].
- **Studio** (Textures page): an Eraser (X) for a cutout block, empty pixels as a checkerboard, the block's Kind
  (Opaque, Cutout) written to its row in `data/blocks.toml` as one undo step (undo and redo refuse a cutout-to-opaque
  change when files have empty pixels); empty pixels are the reserved colour `art::EMPTY` inside the Studio, alpha 0 in
  the file. A new Kind or a painting with holes reaches the game through a rebuild (blocks.toml is built in). Open
  (low): the reserved colour `[254, 1, 253]` can be made on the Palette page; `check=1` names it [0069].
- Models' box paintings live in the block textures' buffer (a 16 MB texel storage buffer), in layers after the blocks';
  a second buffer only if they outgrow it, and raising the layer count comes first [0068]. The BLAS expand pass and the
  bounce pass bind the texel buffer [0068].
- The still-model plan: clutter shades like the ground around it but casts no shadow [0068].

## Glass [0081]

- `see = "glass"` (`blocks::See::Glass`); rows glass, green glass, amber glass (ids 120-122), loose, in the creative
  screen's "made" tab. A glass painting may have any alpha; unpainted glass is its colour at alpha 0.3 with a rim one
  texel wide at 0.8.
- `fs_glass` on the terrain's `vs`, in the screen pass after the sea and the water: blended, depth-tested, not writing
  depth, back faces culled. Lit by the forward light as the water is (direct light, the flat light from around, the sky
  at a grazing angle, the sun's glint). Chunks far to near; faces inside a chunk unsorted. Glass under the water's
  surface draws over the water (`shortcut:` in `frame.rs`; sort the two by chunk when anyone builds under water).
- Light: glass quads join the cutout quads in the second BLAS geometry; `trace` never confirms a glass candidate and
  multiplies `ray_tint` by `mix(1, texel colour, texel alpha)`. Sun, moon, lamp and bounce rays take the tint, so light
  through green glass falls green. Tinted shadows are on.
- `shortcut:` a ray that looks (bounce, reflection) also takes the tint of glass beyond what it hits, since candidates
  come unordered; exact for shadow rays.
- The indirect buffer grew by `MAX_CHUNKS * 16` bytes for glass draws. The Studio paints whole pixels only and never
  turns glass opaque; painting partial clearness ("how clear") is not built.
- (0090 multiplies `ray_tint` by the fluff card's `fluff.light` on the same path; see flora docs.)

## Painted box models [0081]

- (also items-and-crafting / effects) A model part may hold `boxes` beside its voxels: a corner and size in model
  pixels of 1/32 m (`models::PIXEL`), a turn about its middle, and `uv` where the net of its six faces lies in the
  model's painting `data/models/<name>.png` (`Bx::rects`: top and bottom in the first row, the sides below). A box thin
  on one axis is a plane (two faces back to back on one rectangle). A part may rest turned (`turn`). A painting is 8-bit
  RGBA of any size (was 1..128 px a side, 0323), every pixel empty or a palette colour; a box at most 255 px a side; at most 64 boxes a model (`check`, `check_painting`,
  `painting`). A part of boxes alone has one empty voxel.
- Still models are meshed into the chunk and drawn by `vs_still`/`fs_still` into the G-buffer, lit as blocks are; they
  are in no BLAS (no shadow, no light) [0081]. Not built: moving box models in hand or `model=` (the client's voxel
  models still draw voxels only; later ADRs 0114 and 0116 changed that).

## Sky, shadow and hand fixes [0098]

- **Clouds end at the sea:** every cloud ray ends at the sea's sphere (post.wgsl `clouds`), because the sea is not in
  the G-buffer. No cloud is under sea level.
- **Clouds' look:** a filled cell stops light faster, `CL_K` 0.14 [now 0.09 again, 0108]; a cell's edge is half as wide;
  every cell's number is raised by `CL_OPEN` 0.06 in clouds and their shadows alike (`clouds.wgsl`); the march steps are
  4 m near the camera (still capped by the Clouds setting's steps) and the start is interleaved gradient noise;
  lightning strikes from the cloud base. The low deck's base is 250 m, `CL_THICK` 390 (`weather.rs`, held to
  `clouds.wgsl` by a test) [0098, base amended 0105].
- Cost of these fixes: none measurable (the composite's `screen` stage went 1.03 to 0.82 ms); no speed-debt row [0098].

### Water a darker, defined blue [0238, 2026-11-26]
The developer's call ("make water a more dark blue so it's more defined... a bit more refraction"; "primarily
shallow water"): the water's own light `WATER_FOG` (0.015, 0.09, 0.30) in `shader_water.wgsl` and `post.wgsl`,
its absorption `WATER_ABSORB` (1.4, 0.6, 0.22) a metre, at least 2.5 m of tint however thin the sheet, and a
Fresnel floor of 4 % so the surface shows looking straight down. The depth is traced along the ray bent by the
rippled surface (`refract`, index 1.33), so the tint wobbles with the ripples; the bed itself is still blended
under, not displaced.
Alternatives rejected: re-shading the bed along the bent ray (true refraction) would lose its shadows and lights.

## View model, tools in hand, the sun's glint, no seams [0233, 2026-11-26]

- **The view model in front:** the first person's held item and bare arm (`Piece::_p[1]` = 1, models.rs) have their
  depth squeezed into the nearest tenth of the reversed-z range in `vs_model` (`z' = 0.9 w + 0.1 z`: drawn as if
  within 0.11 m), so a wall or leaves closer than the hand never cut it (F9 2026-11-26_14-46-04). Lit where it truly
  is; only its depth moves. Third person draws no view model, so nothing else is squeezed.
- **Tools in hand:** a pick, axe or hammer (a head across its stick) is turned a quarter about its cell's up, its head
  (the model's +x) pointing ahead, away from the eye (`models::tool_turn`; the developer's call, F9
  2026-11-26_15-03-34). A shovel, knife or saw (a flat blade) and the hand axe (`any`, a flat stone) face the eye as
  before: turned, a plate one pixel thick shows only its edge (amended the same day, with the tools' new look below).
- **Tools' and logs' look** (the developer, 2026-11-26: "improve tool and log looks"; drafts, `data/drafts.txt`):
  every tool's stick has grain and a grip wound round its lower 45 % (leather on cast tools, fibre on flint ones);
  the heads were reshaped in `tools/paint_clutter.py` `COPPER` (a pick arcing down to points from a collar, an axe
  with a poll and a flared bit, a socketed shovel, a knife with a guard, a hammer with faces). The species' logs
  (oak, birch, pine, willow, palm, bamboo) get the 32 px bark and end rings `tools/paint_textures.py` already
  painted but never wrote (`data/textures/hd/`); they drew the plain pattern before.
  Second round (2026-11-26, "fix them"): metal shaded once down a whole head (no band a box), a hammer with a
  collar and faces, 4 px knife blades; flint tools their own smaller knapped heads lashed on with tan cord, the
  grip wound in the same cord.
- **What is what in a slot** (the developer, 2026-11-26: "not quite clear when going through the list what is
  what"): a block's cube fills its slot's square (it was 0.8 of it, and whole-pixel texels made a 32 px slot's
  cube 16 px) and shows its painting's 16 x 16 texels from 32 px up (8 x 8, a grey speckle for every rock,
  before); a model's picture is fitted 1 px in, not 3; the seven carried things that drew as a block's cube
  (basket, hide pack, frame pack, raw meat, bucket, water bucket, clay mould) have models of their own. The UI's
  rectangles went from 98,304 to 4 x that (768 a cube); the name shows on hover as before.
- **The sun's glint on water:** by the half vector on the surface's normal (Blinn, 4x the old exponent), not a cone
  about the mirrored ray: under a low sun it is a glitter path drawn out towards the eye, not a round blob with a
  disc in it (F9 2026-11-26_14-52-46). Same cost.
- **No seams:** the shader draws neither the cracks' dark edge texels nor the bedding grooves (ADR 0094's look; the
  developer's call, F9 2026-11-26_14-47-28). The crack rule, the drop along cracks and the mesher's marks stay; the
  marks are now unused (a marked face still never merges, so the mesh pays for them: a row in `docs/perf-debt.md`).
- Replaces: 0094's look (moved to "No longer holds").

## The compiled pipelines kept on disk [0260, 2026-11-27]
Every start compiled the shaders' pipelines anew: about 113 s on the RTX 3070, 65 to 70 s of it the water's
fragment shader (`fs_water`, which inlines three of the scene's ray walks: the reflection's, the refraction's and the
light's shadows), the same build run twice alike, so the driver's own disk cache did not keep them. The client now
keeps a Vulkan pipeline cache of its own (`gpu.rs` `PipeCache`, wgpu's `PipelineCache`): `cache/pipelines-<adapter
key>.bin` in the folder it runs in, read at the start and written whole (a temporary file renamed over it) when it
grew; every render and compute pipeline is made through it. A start with the cache reaches its models in under a
second (113 s without: `run=stand quick=1 planet=768`); the file is 4.9 MB. A file over 512 MB is started afresh.
Alternatives rejected: leaving it to the driver (it missed); a shorter water shader alone (the first start after a
shader change still pays it).
**Side by side (2026-12-16).** A first start, or one after a shader changed, compiled its pipelines one after another: 142 s
(the water 51, `fs_still` 30, the land twice 10.6, the cutouts' and the plants' lit passes 8.7 and 8.6, the gas's light
5.6, nine others 16). Each now has a thread of its own (`gpu.rs` `side_by_side`): 63 and 69 s to the models, 1.9 GB at
the peak. `cold=<n>` on a run (a new n each time) is such a start on purpose, for timing. `tools/playtest.sh` runs the build
once off-screen, so the developer's first start has them compiled.
**One call for the light (2026-12-25).** By then a first start took 110 s: the water's 104, `fs_still`'s 96, the next 35. The time goes
with the ray queries inlined, which every call of `light` brings anew: 34 each in the water's (a call each for lava, oil, the plain water
and the traced) and in `fs_still` (two calls). Each has one call now, and `sun_seen` one of `sun_rays`: 7 and 11 queries, 37 s to the
graphics, the same pictures, the forest's frame the same and a lake's 0.25 ms cheaper. **A new kind of surface sets what is to be lit and falls through
to that call; it does not call `light` itself.** The slowest left are the bounced light (31 s) and the land (25).
**A file that spares nothing (2026-12-25).** When the driver hands the pipelines over from its own disk cache (one per exe name), the
data wgpu gives us looks whole (8.97 MB) but spares another exe nothing, and is never replaced: 106 s of compiling with it, not a byte
grown. So the file is written only after a start that compiled (5 s or more), and dropped when a start took 20 s without growing it.

## Render scale and upscaling [0272, 2026-11-28]
At 2560 x 1440 the GPU bounds the frame (G-buffer and screen passes, both per pixel), so the scene can be drawn at fewer
pixels: Graphics' **Render scale** (50, 59, 67, 77, 85, 100 %, default 100; `render_scale=` on any run). The
G-buffer, effects, trace, temporal, atrous, clouds and screen passes draw at `gpu::sw()` x `gpu::sh()` (the window's
size times the scale, rounded up) into `upscale.rs`'s scene target; an edge-aware upscale and a sharpen (FSR 1's
EASU and RCAS, written again in `upscale.wgsl`, sharpness 0.25 stops) bring it to the swap chain, where the block
outline and the HUD draw at full size. At 100 % nothing changes: the scene passes draw to the swap chain as before.
Measured (developer's settings, 2560 x 1440 detail 8, release, quick, GPU p50 / fps): stand 100 % 6.54 ms / 145,
77 % 5.16 / 183, 67 % 4.42 / 210, 50 % 3.40 / 271; fly 100 % 6.68 / 143, 77 % 5.15 / 173. EASU and RCAS are in the
screen stage. Shots at 77 % keep the blocks' texels nearly as sharp as 100 %; 50 % softens the grass.
Alternatives rejected: a temporal upscale (jitter, motion vectors and history clamping for ghosting) while the spatial
one holds the look at 77 %; it stays the next step if a lower scale is wanted.
**DLSS (researched, not built; the developer's call):** wgpu exposes none, but the `dlss_wgpu` crate (MIT/Apache,
Bevy's; 6.0.1 targets wgpu 30, Vulkan only) does: the instance and device are made through its helpers (they add the
Vulkan extensions NGX needs), and each frame takes the colour, depth, motion vectors, the projection's jitter (its
Halton sequence), exposure and a reset flag on cuts. It needs NVIDIA's DLSS SDK cloned at build time (`DLSS_SDK`),
the Vulkan SDK and clang to build, and ships `nvngx_dlss.dll` (about 40 to 56 MB, unconfirmed) with NVIDIA's licence:
redistribution in the game only, DLSS attribution and NVIDIA's marks in the credits, notice to NVIDIA before a
commercial release, NVIDIA GPUs only. The game had no motion vectors or jitter then (it has both now, below); both are
also what a temporal upscale needs, so the recommendation was: build them for our own temporal upscale first, then DLSS behind a setting on
NVIDIA cards if the developer accepts the SDK, its licence and the DLL. Streamline (NVIDIA's other path) hooks the
Vulkan loader and is not a fit with `dlss_wgpu` there.
Since built: "DLSS" under "Anti-aliasing and sharpness".

## The picture rebuilt over frames under a render scale [0537, 2026-12-21]
Graphics' **Upscaling** (sharpened, rebuilt; default sharpened, 0272's EASU; the developer, 2026-12-21: yes to half scale,
"keep the half scale speed a option if it's too ugly"; `upscale=sharpened|rebuilt` on any run). It acts under 100 % scale only.
- **Jitter:** the view moves by a part of a scene pixel each frame (`upscale::jitter`, Halton in bases 2 and 3), so each
  frame samples other places. `Globals.jit` carries it: the block outline takes it out again, and its z sharpens the
  textures' footprint to the window's pixels.
- **The pass** (rebuild.wgsl, `Gi::rebuild`), between the scene and the sharpen: each window pixel takes this frame's
  samples round it and the last picture where what it shows was then. The motion comes from the G-buffer's distance, the
  two views and the movers (0451); there is no motion texture. The history is kept within what the 3 x 3 pixels show, and
  dropped where the last frame's G-buffer says something nearer stood in the way, on a jump, a resize or a closed map.
- Water, glass, gas and swaying plants have no motion of their own and go by the ground behind them: they come out softer.
- FXAA does not run with it: the edges come out smooth by themselves.
Seen: standing among swaying leaves the picture changes half as much from frame to frame as at 100 % (mean 0.5 of 255 against
1.0; 50 % sharpened 2.6); in motion a little softer. Cost: `docs/perf-debt.md`.
Replaces: 0272's "a temporal upscale stays the next step".

## Anti-aliasing and sharpness [0277, 2026-11-28]
Graphics' **Anti-aliasing** (off, FXAA; default off, which keeps the fixed views) and **Sharpness** (0 to 100 %,
default 85, the developer's picks from the usual settings, 2026-11-28). `upscale.rs` now makes a chain of passes
after the scene: FXAA (NVIDIA's FXAA 2: the edge's direction from four corner lumas, two and four taps along it,
`fs_fxaa`) on the scene at its own size, then under a render scale EASU and RCAS; the last pass writes the swap chain
and the HUD follows it. The sharpen's strength is the setting over 100 (an override constant; 85 % is close to 0272's
fixed 0.25 stops), so it acts only where the picture is upscaled. A change of either makes the targets again
(`upscale::POST`, as the scale). FXAA's cost at 2560 x 1440 is within the run's noise (under 0.2 ms).
Alternatives rejected: TAA or SMAA (TAA needs motion vectors and jitter, open with DLSS in 0272; SMAA three passes
and two lookup textures, for little over FXAA on block edges). FXAA also softens the texels' own edges a little.

### TAA, FSR 3, named scales and light levels [0545, 2026-12-21]
The developer's call: the graphics options players expect, with DLSS wanted and XeSS left out.
- **Anti-aliasing** gains TAA: the rebuilt upscale's pass at full size (jitter, the history followed by motion, clamped),
  then RCAS. **Upscaling** is FSR 1 (EASU and RCAS, as before; the file's `sharpened` still reads), rebuilt (ours) or
  FSR 3. FSR 3 is AMD's, from `wgpu-ffx` (MIT), kept in `crates/ffx` because the published crate is on wgpu 29; it runs
  on any card. `motion.wgsl` gives it the motion from depth and the bodies' own turn; water, glass, gas and swaying plants
  have none, so they may trail. naga 30 refuses its two pyramid passes' `Coherent` images, so that mark is blanked.
- **Render scale**'s steps are named Native, 67 Quality, 59 Balanced, 50 Performance. **Dynamic resolution** (off) steps
  through them to hold the frame cap, down when frames are late, up with room to spare, never over the setting; a step costs 2 to 4 ms (`maker.rs` keeps the pipelines).
- **VSync** is off, on, fast (mailbox; on where there is none) or adaptive; **Low latency** queues one
  frame, not two.
- **Sun shadows** gain fine (up to 8 rays), **Global illumination** off / half / full (4 rays, 7 ms more at 1440p, so in no preset), **Reflections** off / low / high
  (low: what is within reach of the eye, a short ray). The files' old `on` reads as today's picture.
- **Ambient occlusion** (off, low, high) sets only how dark the mesher's corner shade is: the traced bounce light already
  shades what is shut in, so there is no screen-space pass.
Alternatives rejected: rows for bloom, motion blur, grain, vignette, chromatic aberration or depth of field: the game
draws none. HDR, frame generation, XeSS: not asked for.

### DLSS [0546, 2026-12-21]
The developer's call: NVIDIA's licence accepted, its SDK, the Vulkan SDK and clang installed, its DLL shipped.
- **Upscaling** gains DLSS (`dlss.rs`, the crate `dlss_wgpu` 6.0.1 with NVIDIA's SDK 310.9.1), fed as FSR 3 is. A cargo
  feature, off by default, so tests, the gate, the server and any machine without the SDKs build as before (`dlss_off.rs`);
  `tools/dlss.sh` turns it on for the developer's and the friends' builds where the SDKs are.
- Listed only on an RTX card with the DLL beside the exe. Elsewhere, and when it fails in play, its setting is FSR 3.
- One context, NVIDIA's Quality mode, serves every render scale: its model (K) costs 1.7 ms less on an RTX 3070 than the one
  NVIDIA picks for Performance (M), and a step of Dynamic resolution then makes no context (with TAA, one to or from 100 %).
- It takes half the Sharpness setting: with all of it the sky came out hatched.
- NVIDIA's library starts when DLSS is first chosen; it then looks online for newer models by itself (`dlss_wgpu` asks it to).
**The licence** (NVIDIA RTX SDKs, 2024-03-14): the DLL may go out inside the game only, never by itself, nor in this
repository; its licence and notices go with it (`dlss_beside`). Before a commercial release NVIDIA must be told
(developer.nvidia.com/sw-notification). DLSS and NVIDIA's marks must be named on the splash screen and in the credits, and
NVIDIA approves each use of its marks, asked two weeks ahead. NVIDIA GPUs only.
Alternatives rejected: a build that always needs the SDKs; ray reconstruction and its 48 MB DLL (not asked for).
Credits (2026-12-22, the developer's call: a credits page before DLSS goes to friends): the title's and the pause menu's
Credits name DLSS with NVIDIA's trademark and copyright notice (guide 9.5) in words, only in a build with DLSS, and FSR 3
under its MIT licence (`FSR3-LICENSE.txt` beside the exe). A splash screen (2026-12-22, the developer's call) stands 2.5 s before the title when the game is started without
arguments (any key or click ends it; never in a run with arguments, nor when a world goes back to the title): the logo,
"Powered by" NVIDIA DLSS (a DLSS build only), AMD FidelityFX Super Resolution 3 and the engine, and NVIDIA's trademark
notice at its foot. Open: NVIDIA's logos on it and in the credits, which need NVIDIA's written approval first.

## Ray tracing off [0273, 2026-11-28]
Graphics' **Ray tracing** (on, off; default on; the developer's call, 2026-11-28: off means no rays at all, not shadow
maps). Off sets the shader's bit 64 (`settings::gfx_bits`): `trace()` in shader_light.wgsl, through which every ray
goes, returns a miss before its query, so the sun and the lamps light everything unshadowed; the bounce light is off
(`settings::bounce_on`, the flat fill), reflections show the sky and the water is at most simple, whatever their rows
say. The TLAS is still built (its CPU cost stays). Developer's settings at 100 %, release, quick: stand 127 -> 172
fps (GPU p50 7.27 -> 5.39 ms: no trace, temporal, atrous; G-buffer -0.3), fly 140 -> 163.
Alternatives rejected: shadow maps for RT off (the developer chose none); a preset row only.
Open: skip the TLAS build while off.

## Volumetric fog [0275, 2026-11-28]
Graphics' **Volumetric fog** (off, low, high; default off, which keeps the fixed views and the speed baseline; built on the developer's word, 2026-11-28). `fog_march`
(shader.wgsl, a compute pass after the bounce light, bound to the terrain's whole group 0, whose layout is now
visible to compute) marches one ray per 2 x 2 scene pixels from the eye to what the pixel shows, at most 160 m in 8
steps (low) or 320 m in 20 (high), jittered by pixel and frame. The air's density: a mist of scale height 30 m lying
on the ground's height under the camera (`Body::ground_r`, so it fills the player's valley, not only the coast),
0.0008/m rising to 0.0048/m as the sun sinks to the horizon (dawn, dusk), and a haze of 0.00025/m over the sea level
(scale height 600 m), both times the air at the eye (none in space). Each step is lit by the sun times a
Henyey-Greenstein phase (g 0.45) through a traced shadow ray of 256 m (the shafts; none with ray tracing off) and by
the sky. `fs_fog_up` (post.wgsl) blends it over the screen after the water and glass and under the clouds, from the
four nearest rays weighted by how near their distances are to the pixel's; none under water or in lava.
Cost (developer's settings, 100 %, release, quick; the march is timed in the `atrous` stage): stand low +0.9 ms,
high +1.8; fly +0.2 / +0.4; the blend about 0.15 (`docs/perf-debt.md`).
Alternatives rejected: a froxel volume (more memory and a second pass, for light the half-resolution march gives).
Below the sea level there is no fog (the eye sees the sea's surface there, which the G-buffer does not hold); only
on the planet (body 0) for now. Open: the clouds are drawn over the fog undimmed by it; the density's numbers are a first guess for the developer to judge (`fog_k=`); weather (rain, cloud) does not
thicken it yet; no temporal accumulation (its grain is averaged only by the upsample); the shafts were not yet seen
in a shot with the sun behind trees.

## Scattered air [0342, 2026-12-01]
Graphics' **Atmosphere** (flat, scattered; default scattered; `atmo=0|1` over it), the second change of
`docs/research/distant-rendering-and-lod.md`. `atmo.wgsl` `atmo_ray` marches the planet's air (body 0, with a sea and
air) in 12 steps along a ray: single Rayleigh and Mie scattering of the sun (Mie g 0.6), the sun's light to each
step from Schüler's approximation of the Chapman function (no lookup tables), and a share of 0.3 for light scattered
more than once (from a sun 0.1 higher, so the twilight sky away from it is not black). The air is Earth's made
thicker and lower for a 3.9 km planet (realistic but exaggerated): scale heights 500 m and 150 m, Rayleigh 12 and Mie
2 times Earth's, thinning to nothing 2500 m over the sea (`ATMO_TOP`, frame.rs `sky_left`; 1500 m until 2026-12-23, which left an edge: "have atmospheres be an gradient", and a star now shows by how dark the sky behind it is); the sun's own path is taken as on a world 25 times as wide,
since on one this curved it crosses at most ~4 air masses and a sunset would not redden. The sky (`sky_colour`, which
the bounce rays and reflections read too) is that light to the air's top, its sun disc, glare and night glow as
before; the composite gives every body's ground `c * T + L` along the pixel's ray to it, far clouds the same. Under
cloud both blend back to the flat sky and fade by the overcast's share, whose grey the scattering does not know; none
under water or in lava. Alternatives rejected for now: Hillaire's lookup tables (a transmittance and a sky-view
table a frame, read by `sky_colour`): the same picture faster per pixel, but new textures bound to every pipeline;
the spike first. Replaces: the flat fade's colour and rate (post.wgsl `air`, a third of the way by 1 km) and the hand-made sky's gradient and
low-sun red while it is on. Open: its cost; the moon's light is not scattered (night is the old glow); the fog
march's haze (0275) still adds over it near the eye.

### The air before land is the unbroken ray's light, as much as is gathered by the land [0353, 2026-12-02]
`atmo_ray` marches every ray to the air's far side, through the sea's sphere too, in its 12 steps; a ray that ends
sooner (on land, a cloud, the sea: `tc`) takes its share of each step, and for the air's light the unbroken ray's,
`ATMO_ROLL * (1 - exp(-l * gain))`, times the share of `l` gathered by `tc`, a channel each; what comes through, `T`,
is the air's up to `tc` as before. A ray to the air's far side is as it was: the sky, the sun's reddening and the rim
from orbit do not change. Why: the developer, 2026-12-02, of the views from 150 to 400 m: "make the blue less
intense". The sky's gain (72) and soft roll taken on the short path alone made 300 m of air before land a third of
the whole sky's light in blue and a quarter in red, a blue wash over all that is seen from a hill and a sand hill
1 km off blue-white; now it is a fifth of each of the sky's colours that way, the sky's own hue, and land keeps its
colours. What ends a ray near the air's far side (a high cloud, a ridge on the skyline) has nearly all the sky's
light before it, so it meets the sky. No constant of its own, no step more a pixel.
Test: gi.rs `the_air_scatters_as_air_does` (the like share at 300 m and 1 km, a cloud under the air's top against the
zenith, no seam at the sea's horizon).
Alternatives rejected, each built: a long path's light times what the land loses, `f(l / (1 - T)) * (1 - T)` (the
textbook rule: right where the air is thick, but on this planet red never is, so a cloud under the air's top had a
quarter of the sky's light beside it and far clouds went grey; the review found it); the same share with the ray
stopped at the sea's sphere (an arc of clear land past the line where a ray stops meeting the sea); a fixed share of
the gain for such rays (a number to tune, never filmed).
Amends: 0342's `c * T + L` for a ray that ends in the air.
Open: a ray that ends close to the eye is a small part of its first step (the steps are the whole ray's, up to
650 m): its light and loss are that step's by the part, good where the air is even; `sky_colour` under the horizon
(a ray that misses everything drawn, a reflection downwards) is dimmer than it was, up to three times.

## Texel relief [0290, 2026-11-29]
A Graphics setting, **Bump mapping** (`texel_relief`, off by default; `bump=k` on the command line, 0 off, 1..15 the
tilt, the setting's on is 2): on a full-texel face that is not sloped or joined, each texel's shading normal is tilted
by its painting's brightness gradient (luma 0.3/0.5/0.2 of the texel and its neighbour in u and in v, times k/2), so
sand, stone and bark read as rough. Only the direct light's cosines (sun, moon, lamps) take it, and only where the
true normal faces the light, so the shadowed side and every shadow ray stay the geometry's; bounce, reflections and
the G-buffer's normal are untouched. Off by default for its cost: G-buffer +0.7 ms walking at the spawn at 1440p
(def walk 82.7 -> 77.8 fps), nothing standing at the F9 view. Before/after: noon, sunset and a lamp-lit cave in
`out/texel-relief-ab.png`. In a lamp-lit cave it barely shows: the walls' light is mostly bounce and the lamp's falls grazing, and k = 4 or 6 only
darkens them; relief on the bounce light is left open. Skipped under flat colours. Alternatives rejected: k = 6 (sparkles at a distance); height from a separate painted map
(every texture would need a second painting).

## Air read-out [0072]

(also sky-weather-and-water)
- `Body::over_sea` gives metres over the sea (`Body::sea` is a layer number); both the server's `ToClient::Air` and F3
  use it. The read-outs share the grid's two-slope lapse `air::Params::cool` (0.1 K/m to 150 m, 0.015 above). Above the
  air's top layer (1500 m over the sea) F3 says there is no air; `Weather::here` holds it there too. Left: F3's top uses
  the nominal 1500 m (the grid's is `max(1500, ground + 30)`).

## Clouds of lit cubes in three decks, and gas that looks like them [0392, 2026-12-07]
The developer, with a picture of voxel heaps over a sea at sunset: "Make our clouds or any gas that is visible this
breathtaking vibe", then "clouds are at different elevations and relevant movement like real life", "Different shapes
thick and wide".
- **Exact cubes.** A ray walks from cube to cube (`cl_march`, clouds.wgsl); a cube is filled, shaded and lit once, at its
  middle. 8 m cubes, 16 m for Clouds "low" and in the water; they double in width with distance. "volumetric" reads the
  same field where the ray is, without cubes.
- **Three decks** over the sea: heaps, flat sheets and towers with anvils from 250 to 640 m, flakes at 770 to 820 m,
  streaks at 1060 to 1085 m.
- **Movement.** Each deck rides the air grid's wind, smoothed (weather.rs `smooth_wind`); the upper decks go faster and turned
  from the low one. Two lives of 300 s overlap, and their noise is blended before the edge is drawn, so a cloud moves,
  grows and dissolves, with no cube half there.
- **Light.** A march toward the sun with three scattering terms, the sky's colours from the air table, and glowing rims
  against the sun. A low sun is rose: the air has an ozone term (`ATMO_BO`), and `atmo_tone` is one dusk palette for the
  sky, the haze, the clouds and the water. The palette is taste, not physics.
- **The water mirrors the clouds** (`clouds_in`, shader_water.wgsl): coarse cubes, from a map since 0400, on the planet only,
  and only with the eye in the air.
- **Gas** is the next entry's.
Cost: over the frame budget at 2560 x 1440, accepted for now (`docs/perf-debt.md`).
Replaces: 0389, and 0076's and 0105's slab of 64 m.

## Billows of gas are balls of lit cubes [0395, 2026-12-08]
The developer, of the clouds: "Can we make our particles for soot and steam etc... get the same treatment?" 0392 had
painted cubes on a flat card turned to the camera; a column of them read as cards.
- **A billow** (`face = "puff"` in `data/effects.toml`: smoke, steam, breath, poof, ash, dust, an impact's cloud and
  fireball, a meteor's and a lava bomb's smoke) is a ball in a grid of 10 x 10 x 10 cubes (5 where those are under a pixel or so). The ray
  through a pixel walks them (`fs_puff`, shader_sky_fx.wgsl); the clouds' noise says which are filled.
- **Its cubes stand level** on the ground under it and do not turn with the camera or spin.
- **Light** as the clouds': through the gas toward the sun, three scattering terms. A fire under it lights its underside.
- **It crumbles** cube by cube over the last of its life (`FxGpu::angle` is a billow's age).
- It draws in as the eye comes into it: the eye is never inside one.
- Soot is near black over the flame and greys as it rises.
It cast no shadow until 0400.
Cost: `docs/perf-debt.md`.
Replaces: 0392's flat billows.

## Gas is seen through, and lit as a whole [0397, 2026-12-08]
The developer: "Fix the shade for gasses and make it see though". 0395's gas was opaque, and in a tree's shade it was a
speckle of light and dark cubes.
- **Seen through:** the longer the way through a billow's cubes, the less shows behind (`PUFF_THICK`). One over a metre
  in radius hides more by its size: an impact's dust hides the land, a fire's smoke does not. It also fades over the
  last of its life.
- **Drawn over the finished frame** (`Gi::gas`), after the clouds, far to near (`Fx::gas_last`), no longer into the
  G-buffer. The G-buffer's distance ends it at the ground and at things that stand in it.
- **Lit at the four corners of its square**, the mean of four places each, blended between: the sun's and the lamps'
  shadows and the sky overhead are traced there, once a billow since 0400. Traced at each cube, the light through leaves was the
  speckle.
- **The air, the fog and the water before the eye** are worked out once a billow.
Limit: two billows that cross are blended in the order of their middles. (Gas behind water, glass or a cloud was drawn
over it until 0400.)
Cost: a little under 0395's at the median (`docs/perf-debt.md`).
Replaces: 0395's opaque billows with a depth of their own.

## Clouds and gas drawn for less, and gas behind water and glass, with shadows [0400, 2026-12-08]
The developer: "optimize our new gasses and clouds [performance]", then "Fix known limits" (0397's, and no shadow).
- **A quarter of the clouds' rays a frame.** One in four half-resolution pixels is marched, in turn; the others are taken
  from the last picture, moved to where those clouds are now (`fs_clouds_join`, post.wgsl), or marched where that does not
  hold: a near cloud in fast flight, an edge of the land, a jump. `clouds_res=half` marches all of them, the reference. A
  still camera sees the same picture; a moving one a slightly softer one.
- **The water reads a map of the clouds** round the eye (`fs_clouds_mirror`, an octahedron of 1024 x 1024), a sixteenth of it
  redrawn a frame. It marched them for each pixel of water before. The map's rays go further (64 steps, not 24), so the far
  clouds low over the horizon are in the water too.
- **A billow is lit once** (`cs_puff`, a compute pass), not in the vertex stage of each draw.
- **Gas behind water or glass** is drawn before them, and the gas in front after, each pixel cut at the nearest of those
  surfaces (`Gi::veil`, a depth drawn only in frames with gas). The clouds before a billow are part of the air before it.
- **The clouds come before the water and the glass** when the eye is under them: they were painted over window frames.
- **Gas shades the ground** (`fs_puff_shade`): each billow leaves the share of sun it lets through in a target, and that is
  taken off the direct light once a pixel, as far as one ray says the sun reaches it. A lamp's light in a cave or a house
  stays. A fireball casts none.
Limits: the water's own surface takes no shadow of gas; from up among the clouds they are still drawn over a pane.
Cost: `docs/perf-debt.md`.
Replaces: 0392's march in the water, and 0397's limits and its light in the vertex stage.
Amended [0538, 2026-12-21]: what the join cannot take from the last picture is marched by a draw after it, only where the join
left a depth of 1 (`clouds_left`), not in the join: with the march in its shader every pixel of the join was slower. The
picture's own edge pixels take the last picture too when the camera stands still.

## Gas is see-through blocks on the world's grid [0401, 2026-12-08]
The developer: "Make the steam and soot still as see trough and clean but more voxy and blocky". Each billow had cubes of its
own, ten across, and twenty billows over one another were a blur.
- **One grid for all gas** (`puff_grid`, shader_sky_fx.wgsl): the cubes are a power-of-two share of a block, along the blocks'
  own columns and layers, so billows that overlap fill the same cubes. The cubes stand still and the gas drifts through them,
  as the clouds' do. Two to four across a small billow; a large one's (ash, an impact's dust) are whole blocks, and more
  only where it is about ten of them across: at two to four they were slabs of 10 m.
- **Thin before the eye:** a cube within five of its own widths fades, so no pane fills the view.
- **A pane a cube:** a billow shows its front cubes only, each one even see-through tone, its faces lit apart as a block's.
- The shadows fall by the same cubes.
Replaces: 0395's grid of 10 x 10 x 10 a billow, and 0397's way through every cube of it.

## The light texels' table: a land texel lit once a frame [0433, 2026-12-10]
Every pixel of a light texel works out the same light from the texel's middle (0108), and near the ground at 1440p a
texel covers tens to hundreds of pixels, each tracing the same sun and lamp shadow rays (three torches in view cost about
9 ms of a 20 ms GPU frame). So, after the land's depth prepass, its seen pixels whose light texel is two pixels or more
across ask for it in a GPU hash table (`fs_land_request`, early depth test where the GPU has it; 1M slots of a 32-bit
hash, linear probing up to 8, 256K texels, 29 MB); a compute pass (`tl_light`) lights each asked texel once, and `fs`
takes the light from the table, the full key compared. Anything not in it (full, a probe too long, a hash shared by two
keys, a slope or still lit where it is, the far land drawn without a prepass) lights itself as before: the picture is
the same, to the rounding of the point the first asker gave. The G-buffer pass is split in two around the compute pass.
`tl=0` keeps the old path. The models draw their depth first too, their light with an Equal test.
Alternatives rejected: a subgroup vote that let one lane of each texel trace (measured 0.75 ms of 10: a warp still
waits for its slowest lane, so only fewer warps tracing helps); dropping lamp rays where their light is faint (changes
the picture).
Open: the lamps' rays in the bounce's hits and on the water (about 3.4 ms of the same view) are still traced a pixel.

### Small light texels through the table where lamps reach; the water's lamps by one ray [0444, 2026-12-10]
Where the lamp grid's cell of a light texel's middle holds a lamp, a texel of one to two pixels goes through 0433's
table too (`tl_worth`, `lamps_reach`); elsewhere the two-pixel rule holds, since a look-up costs about what the sun's
rays do (the forest view, no lamp: the wider rule everywhere cost 1.2 ms more than it saved). The table holds 512K
texels in 2M slots (57 MB). The water lights each lamp with one shadow ray to its nearest point, as a bounce's hit does
(`lamp_one`): a lamp's soft edge does not show on rippled water. `tl=1` and `wl=0` keep the old paths. Measured with
`gbsplit=1`, which cuts the G-buffer pass after each draw group and times it (`gb_p50`).
Alternatives rejected: the cutout blocks' and the fluff's texels asked for too (sim: their request pass cost 0.4 ms for
0.15 saved); a depth prepass and the table for the far land (forest: +0.4 ms).
Open: the bounce's lamp rays (one a lamp already) and the models' light (1.4 ms on the torch view) are a pixel each.

### The clouds' mirror in 32 strips; `gbsplit=1` times the screen stage's parts [0448, 2026-12-11]
The water's mirror of the clouds (`gi.rs` `STRIPS`) is marched one strip of 32 a frame, so the whole map is new every
32 frames instead of 16 (a quarter of a second at 140 fps; the clouds drift under one of its texels meanwhile, and a jump
or a change of the clouds draws it whole). Sim quick, three interleaved runs each: the mirror 0.30 -> 0.19 ms, GPU 6.88 -> 6.65.
`gbsplit=1` also cuts the screen stage (`sc_p50`: cl_half, cl_mirror, composite, veil, comp_draw, fluids, clouds_up, rest;
`gpu.rs` `SC_STAGES`) by reopening the composite pass; off, the passes are as before. The ambience's look round (0447) is
spread over nine frames, one ring each (`ambience::Scan`), still one answer a second: 0.7 ms on one frame's thread became 0.1.
Alternatives rejected: the players' bodies in a TLAS of their own, asked by the shadow rays that miss the land (sim: frame
thread -0.47 ms, but the lit passes +0.2 ms GPU for the second query, with a box round the bodies too; sim is GPU-bound);
a nearer depth prepass for the models (`prepass_m=200`: +0.4 ms GPU).

## A moving body's bounce light goes along with it [0451, 2026-12-12]
The developer's report: in third person, in armour, light and shadow made the textures seem to move. Two causes:
- The bounce light's history was looked up as if everything stood still, so on a walking body it stayed behind and slid over
  the armour. The 16 nearest players and animals now tell post.wgsl their feet, up, turn and size (`Mover`), and a pixel on one
  looks its history up where that point of the body was last frame (`moved`); its history is at most 12 frames while
  it moves, as its limbs swing besides.
- A dressed look's plates (0300) that sat flush lay in one plane and flickered (30 pairs on a chimp in copper): each is now
  a hair off the last.
Alternatives rejected: a motion a pixel in the G-buffer (4 bytes a pixel for a few bodies).
shortcut: a body is a round post here, so a wall an animal brushes along is taken for it; a limb's own swing is not followed, and carts and loose blocks are not movers; give pieces their own motion if that shows.

## Open

- A wider smoothing or a separate sun-visibility target if the 3x3 is
  not enough [0098].
- Whether bare crowns should cast no shadow in fast leaves (0090 answered with light through twigs) [0088].
- Animals' shadows and moving limbs wait for a cheaper way to keep moving things in the traced scene [0119].
- Other players' held light and shadows step at 1 Hz until players are drawn moving [0117, 0119].
- The cubes (hotbar and others) show summer paint only [0098].

## The eclipse loop's early out [0368, 2026-12-03]
- **The eclipse loop's early out** (shader_light.wgsl `left_by`): a body off the line to the light by more than its
  radius and the light's spread is skipped before its asins. 160 pieces near Terra set 160 bits of the eclipse mask,
  every lit pixel looped them all: most of the G-buffer's cost after a break (11.4 ms with the masks, 4.0 without).

### The light's idle loops skipped: an empty lamp cell, an empty eclipse row [0530, 2026-12-18]
`light_by` (shader_light.wgsl) returns as soon as the lamp grid's cell of the point holds no lamp, before the short
list of the three strongest is set up and walked; and it walks a receiver's eclipse row (the sun's eight words, the
moon's at night) only when two loads say a word of it is set (`far_off` walks every body as before). The light is
the same: the fixed viewpoints, a lamp scene and a night scene differ from the old build's by no more than two runs
of the old build do. Every lit pixel of the land, the water, the plants and a bounce's hit ran both loops for nothing
in a view with no lamp near and no eclipse. The developer asked for the two biggest GPU wins, quickly.

| run (quick, planet 6144, seed 1337, defaults, release, by turns twice) | GPU p50, ms | G-buffer | screen | trace | GPU p99 | frame p99 | frame thread's own work |
|---|---|---|---|---|---|---|---|
| `stand` before | 4.51 / 4.52 | 1.46 | 2.72 | 0.16 | 5.62 / 5.63 | 5.75 / 5.78 | 1.18 / 1.42 |
| `stand` after | 4.37 / 4.07 | 1.27 | 2.47 | 0.15 | 5.25 / 5.14 | 5.35 / 5.26 | 1.33 / 1.25 |
| `fly` before | 4.30 / 4.31 | 1.80 | 1.99 | 0.28 | 5.10 / 5.13 | 5.58 / 5.58 | 1.29 / 1.35 |
| `fly` after | 3.98 / 3.98 | 1.48 | 1.98 | 0.25 | 4.78 / 4.84 | 5.23 / 5.26 | 1.21 / 1.21 |

(The stages are the second pair's; a build's first run compiles its pipelines and reads high, `stand`'s 4.37.) Alone
(play build, `gbsplit=1`): the lamp cell 4.70 -> 4.40 in `stand` and 4.50 -> 4.32 in `fly`, with the eclipse row 4.25
and 4.20. No CPU cost: nothing but the shader changed.
Alternatives rejected: one sun ray on water (0.27 ms of the sea view, but a shadow's edge on water turns hard); the
sea's bed lit cheaply under deep water (1.0 ms of the sea view, but the land's pass does not know the water over it:
by sea level alone a dry pit or mine under it would lose its shadows and lamps); the aurora asked for the night
before its sines (no gain). `docs/perf-debt.md` has what the two views' time is now.

### GPU round two: what was measured and why nothing was kept [0531, 2026-12-18]
Nothing in the renderer changes. The list left by 0530 was gone down, largest first, each idea built and measured
alone (play build, `gbsplit=1`, job slot); none saved 0.15 ms without changing the picture, so none is kept. What
holds is the list's corrected sizes, and a third measured view, 150 m over a forest (`docs/perf-debt.md` has its
run line), which is where the time is:

| view (quick, planet 6144, seed 1337, defaults, play build) | GPU p50, ms | G-buffer | screen | trace | GPU p99 | frame p99 | frame thread's own work |
|---|---|---|---|---|---|---|---|
| `stand` (the sea) | 4.25 | 1.37 | 2.52 | 0.14 | 5.0 | 5.1 | 1.44 |
| `fly` (dusk, an aurora's sliver) | 4.15 / 4.11 / 4.09 | 1.57 | 2.04 | 0.25 | 4.87 | 5.24 | 1.37 / 1.32 |
| 150 m over a forest | 10.11 / 10.06 | 6.89 | 2.13 | 0.81 | 11.55 | 11.8 | 1.76 / 1.79 |

| tried | measured | why not |
|---|---|---|
| the sea's bed without `light` where the sea is over 17 m deep (the bound) | `stand` 4.25 -> 3.91: 0.33 ms, not 0530's 1.0 (far land 1.04 -> 0.81, the rest is the bed's own drawing and 0.17 of sky) | knowing the water is there takes the sea's depth before the land, about 0.3 ms of its vertices again: nothing left; by sea level alone a dry shaft lights up |
| the aurora clipped to the night's side of its ray and not marched behind an opaque cloud | `fly` 4.10 -> 4.03 | 0.07 ms; its 0.5 ms is the lit sliver's own march (in `comp_draw`), so only half size is left, a taste call |
| the clouds' march capped at 48 steps (the bound) | half-size pass 0.72 -> 0.55, over the forest 0.71 -> 0.47 | the rows at the horizon need their 200 steps: far clouds go missing; the pass costs the same in all three views because the horizon is in all three |
| a shadow ray ended at its second leaf face, the solid land asked by a second query | forest 10.06 -> 10.42 | slower |
| no lookups for leaf candidates past the second face (the bound) | forest 10.06 -> 9.81 | 0.29 ms at most, and the exact test needs the lookups |
| the light texels' table for far texels too | forest 10.11 -> 10.15; with requests out to 2 km 11.21 | nothing, then worse |
| one sun ray on water behind a lower tier | not built | Shadows "sharp" is that tier already (one ray everywhere) |

Alternatives rejected: the water's sky in its mirror (0.22 ms), reflection ray (0.17) and ripples (0.15) and the
sky's pixels (0.15 to 0.19): each is its picture (the mirror's sky is the scattered air marched a pixel), nothing of
them idle. Open: the canopy's shadow rays, 1.6 ms low over a forest, need the leaves apart from what stops a ray
(`docs/perf-debt.md`); the forest's 1.67 M quads cost 2.4 ms of vertices, the mesh's levels' to lower.

### The forest's shadow rays in two queries: built, measured, not kept [0532, 2026-12-18]
Nothing changes: a shadow ray stays one query over a chunk's land, its cutout quads its BLAS's second geometry. The
redesign 0531 named as open was built whole and is slower in two seasons of three, so it is not merged. Built: fast
leaves (a cutout quad that is not glass and whose block lets light through, in a chunk with info bit 18) left out of
the land's BLAS and put in a BLAS of their own by `expand` (the same cutout range expanded twice, the quads left out
given a NaN x); a mask bit a kind (land, stills, leaves) on lanes 0 and 1 and one bit for all on lanes 2 and 3; a
shadow ray asking the land and stills first and, if nothing stopped it, the leaves alone, ended at the second face.
Glass, torches, fancy leaves and stills stayed with the first query, so what stops or tints a ray was unchanged.

| 150 m over the forest (quick, planet 6144, seed 1337, play build, `gbsplit=1`, job slot) | GPU p50 old, ms | two queries | G-buffer | trace | frame thread's work |
|---|---|---|---|---|---|
| time 0 (autumn) | 10.09 | 9.95 | 6.87 -> 6.59 | 0.81 -> 0.85 | 2.16 -> 2.23 |
| `time=149625` (summer, noon) | 15.93 | 16.74 | 12.00 -> 12.50 | 1.54 -> 1.74 | 3.42 -> 3.56 |
| `time=450225` (winter) | 9.03 | 9.71 | 5.88 -> 6.35 | 0.73 -> 0.83 | 1.99 -> 1.92 |

| spike | forest, time 0 | says |
|---|---|---|
| the land's BLAS with no leaves, no leaf query (the bound; shadows wrong) | 10.01 -> 8.10 | the leaves in the tree cost 1.9 ms |
| two queries, the leaves' ended at the second face | 10.09 -> 9.95 | asking the leaves apart costs 1.75 of that again |
| the same, ended at the first face (the bound; shadows wrong) | 9.69 | the faces past the first are 0.26 |
| one query, ended at the second face, the solid land by a second with `CULL_NO_OPAQUE` (0531) | 10.06 -> 10.42 | culling by flag walks the same tree |

Why: the premise was that a ray under a canopy pays for every leaf face after the second. It does not: what costs is
getting to two faces, and the rays that never do: from a crown's top under a low sun through the crowns beside it,
and through bare crowns, where each face met is a texel asked and mostly passed. Those walks are the same in either
tree, and two queries add the solid world's walk and a second BLAS a chunk to every ray that looks (the bounce).
A run with `shot=` reads 1.3 ms lower over the forest (8.7): compare runs with it or without, not across.
Alternatives rejected: stopping a ray at its first leaf face (1.6 ms, 0531's switch) is a darker forest floor, a
look change. Open: summer at noon over this forest is 15.9 ms of GPU, 12.0 of it the G-buffer (2.37 M quads; land
5.9, the fluff 2.45, cutouts 1.55): not looked into; the leaves' cost to a ray is their count in the tree, so
a coarser shape for a crown's shadow (whole crowns, not faces) is what is left to try, with a look to judge.

### The map leaves the world behind it out; `map_world=1` draws it as before [0534, 2026-12-20]

From the developer's words: the game idles with high GPU use; look for what spiked it.

- **Only the map is drawn while the map is open.** The globe page covers the whole screen, so the frame no longer
  runs the G-buffer, the bounce light, the trace, the clouds or the water for the world behind it; the screen pass
  clears, the cleared scene is still upscaled (the TLAS record runs too), and the map's opaque backdrop and UI are
  drawn over it (the backdrop was 0.94 alpha over the world). Closing the map drops the light's history
  (`gi::drop_history`) so the first world frame after it starts its rays and averaging anew. `map_world=1` keeps the
  old path as the reference to measure against; `hud=0` still draws the world (a film's frames hide the menus).
- Measured on the developer's save (bugs/2026-12-20_12-22-26, seed 32482500, planet 12288, `settings.txt`,
  2560 x 1440, play build, offscreen, the PC's desktop also using the GPU): map open with `map_world=1` GPU p50
  22.1 / 22.2 ms (G-buffer 6.8, screen 12.3, 43 to 48 fps), without it 7.1 / 6.2 ms (G-buffer 0, screen 6.2 to 7.1,
  137 to 149 fps); what is left is the map's own picture (the globe's shader and the UI). Before the change, on the
  same save at a quieter moment, the map read 11.6 ms (11.7 with `gbsplit`); the desktop's other GPU use moves the
  absolute times.
- The world at idle is unchanged: 8.3 ms in this base with these settings, 6.97 ms without the save's edits at the
  same view and settings, and 6.67 ms on the Dec 17 release build at that view, so no recent code raised it.
  `docs/perf-debt.md` has the row; the map's own globe shader and the world's open costs stay there.

### Sun shadows kept between frames [0548, 2026-12-21, amended 2026-12-23 and 2026-12-24]
Graphics' **Reuse sun shadows** (`keep_shadows`, default on; `sun_keep=n` on any run: 0 off, 1 all traced, 8 the setting's).
The developer's go-ahead, 2026-12-21; the look is theirs to judge.
- A pixel of plain land takes its sun share and tint from last frame's picture (`sk_buf`, 8 bytes a pixel, two halves),
  found where the point was on that screen, if the same light texel was there; past some 10 m (a pixel over 1 cm) any answer of
  the same block face there or within two pixels will do. One block of 8 x 8 pixels in 8 is traced anew a frame (`sunkeep.rs`,
  `sk_find`). The share is kept in eighths, so Fine shadows' steps hold; the half a frame writes is cleared first, so nothing
  older than the frame before is taken; only land and plants drawn after their depth pass keep an answer (far land never does).
- Shots keep none, so a view is the same from run to run.
- Whole blocks take turns because the GPU shades 32 pixels together: 2 % of misses strewn among swaying leaves cost all
  that was gained.
- Grass, reeds and the other plants keep theirs too (2026-12-23): any answer of the same plane there or within two pixels, near and
  far, as they sway (`still_tag`).
- A plant's pixel with no answer of its own does not trace while it is drawn (2026-12-24): it takes the nearest answer and lists
  its ray (`sk_asks`), and one compute pass after the picture (`sk_trace`) traces the list for the next frame. A plant's shadow
  is so one frame later than it was; with no answer near it traces in place, as before. Plants in a moving ball (below) ask
  in every other block of 8 x 8 pixels a frame. Land still traces in place: listing its rays too was slower (forest, reeds).
- Traced every frame: round a player (3 m from the middle; one's own 1.5 m and its last step, `SunKeep::body_ball`, since the
  grass at one's feet fills the screen) and a chunk just built (32 m), eight such places at most, players and the
  nearest first, and a near chunk emptied or dropped; everything when more are new than that, after a jump, a resize, a closed map or a sun that turns fast (a slept night).
- Slopes, models and water are traced as before. A light rebuilt from one ray in eight, not a filter: a shadow's edge is as
  sharp as it was, at most two rounds late.
Alternative not built: the sun's rays in a compute pass of their own, which would also take the ray code out of the
land's pixel shader (switching rays off saves 7.3 ms, skipping them 2).
(Only the ground and players cast traced shadows, so nothing else can trail its own.)

### Metal mirrors less than half as strongly (ADR 0637, 2026-12-23)
The developer's call (report 2026-12-23_19-46-12): `METAL_MIRRORS` 0.45 scales every block's `metal` where the shader mirrors.

### Machines carry one signal light, and lamps are seen from afar (ADR 0673, 2026-12-24)
Every machine that makes, digs or generates has one signal light on its highest level top (a machine of many blocks: a larger one on the middle of its roof):
**green and still = works, amber and breathing = waits** (nothing to do, output full, held by a switch, no sun), **red with two short blinks = stuck**
(`engine::factory::Why::sign`). Colour is never the only sign: each has its own beat. Open fires, lamps and heaters carry none. A battery or flywheel has one
too since 2026-12-26: green while it holds charge, amber under 8 % of its fill until it is over 12 % again, never red. The server asks a twentieth of the
machines each tick and sends changes alone (`ToClient::Signs`); everyone gets all of them on joining, so a base shows its colours from orbit.
Lamps are traced to 48 m as before; past that `glints` takes over: light thrown on the ground without a shadow to 400 m, held in by the room's walls (six distances
looked up in the world, not a ray), and a point with a glow at any distance, those too close to tell apart as one. A closed or roofed room shows by its windows only,
and by day none show. A thread sorts them for the camera, the frame thread uploads the finished list. At most 512 thrown lights, 512 bulbs and 6,144 points, nearest first.
A model that no other message sets going plays `working` while its light is green; its moving parts, sparks and steam are set by `tools/model-motion.py`, which moves
boxes the model already has, so no painting changes. No block, item or save bit was added; the protocol is one up.
The developer asked for both (2026-12-24, "machines that look alive" and "factories at night"); the colours, beats, sizes and which part turns are Claude's picks, not yet judged.
Alternatives rejected: a painted lamp in each model (cubes and multiblocks have no model to paint, and its state is not in the model); more traced lamps (their cost grows with
their number near the camera).
Cost on the dev PC in the biggest factory: nothing measurable (docs/perf-debt.md). Open: machines aboard ships show no light yet.

### Nights without air are starlit (ADR 0693, 2026-12-25)
The developer: "Also improve all outdated of unclear look in the game". On a world without air a night's ground was drawn at 1 to 6 of 255: one
could not see where one walked. Drawing only, no ground changes.
- `STAR_AMB` (shader_light.wgsl, and frame/airs.rs for the flat fill when bounced light is off) is the stars' light on open ground, for the
  body the camera is at, if its row has no air. Bounce rays that leave bring it, so a cave stays as dark as it was.
- `gain` (a body's row, 1 to 3, 1 if left out) is how much wider the eye opens there, for the sun's light and the stars': Mercury 1.5,
  Ceres 2, whose rock is the darkest one walks on.
- Both fade from 0.3 to 1.5 radii over the ground (`eye_opens`), so from afar a world looks as it did and its night side is black.
- `hard ice`, the most of Europa's ground, had one tile with a large mark in it that read as rows of birds. It has four plain ones now, whose
  edges are calm enough that any two join.

## No longer holds

- A broken body's small pieces drawn as one mesh each [0368]: no planet breaks since 0404.
- 0389's cloud cells (a column of one 16 m cell with a tone and four light layers, `cl_sample`, `cl_vol`, `cl_wind`):
  replaced by the decks of cubes above (2026-12-07).
- The cracks' and bedding planes' lines on rock faces (0094's look): no longer drawn [0233, 2026-11-26].

- 0108's 0.15-wide cloud cell edge, its smooth per-pixel cloud light on the cell path and its "more forgiving" soft
  heaps: the cell path is crisper and per-cell (2026-12-06, above); the volumetric look keeps the smooth edge.

- 0022's "no axial tilt" and its orbit numbers (moon at 2.83 planet radii, 40 degree inclination, 20 minute day):
  replaced by 0041 (30 minute day, 2 degree inclination, Luna moved out), 0055 (tilt) and 0027; see bodies-and-orbits.md.
- 0022's plan of shadow maps / ray marching in compute: not taken (option 3, ray queries, holds).
- 0072's lamp reach 12 m and lamp grid 4 m: now 24 m and 8 m (0072's own). Its random per-pixel lamp aim: replaced by
  0108's fixed rays.
- 0098's white-noise to low-discrepancy sun disc point (option c): replaced by 0108's noiseless 2/4 rays.
- 0098's cloud base at 100 m: replaced by 0105 (250 m); its `CL_K` 0.14: replaced by 0108 (0.09).
- 0038 C and 0072 are history for their bug reports; their fixes stand as above.
- 0068's "fancy leaves are the default": replaced by 0069. 0069's "fast leaves are opaque in the drawing": replaced by
  0088 (open holes; rays still opaque).
- 0068's spike light options 1 and 2 (opaque to rays; five queries at most): not taken.
- 0085's status "proposed": built (the code has `joins`).
