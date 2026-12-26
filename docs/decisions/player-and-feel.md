# Player and feel

Movement, sprint and swimming, building like Lay of the Land, health, hunger, breath, death and its cost,
carrying, the first night, the journal and the event list, aiming at things, chat commands and the debug UI,
settings pages and key bindings, the HUD's look and navigation, the keys page and the playtest menu. What holds
today. Numbers in brackets are the ADRs (`archive/NNNN-*.md`) a decision came from; INDEX.md lists every number.

## The developer's calls

- A third-person view on F5, "front/back like minecraft" [0208].
- The character is animated, the other players have models too, and there are different species and coloured
  monkeys, one given at random to a client the first time it joins a universe [0209].
- Survival needs a first, simple health and hunger; damage is from **impact** (the speed lost to something solid, any
  direction), not from the height fallen: a slow landing from a Luna cliff costs little, a fast hit kills whatever
  the gravity [0040].
- Empty hunger kills, now that there is food [0210]. The bars: one smooth bar each that empties towards its sign
  (a green cross for health, an orange stomach for hunger), number at the inner end; icons 28 px in four tones; "keep
  the colors and the health symbol", the stomach redrawn until it looked right [0040].
- Mining and building like Lay of the Land: shape tools yes, physics on the world yes, blueprints yes, terrain
  sculpting no. Bare hands dig and place single blocks; the good building options belong to a build hammer [0017].
- Carrying, death, first night, journal (all the recommendation): the ape starts with the hotbar's 9 slots and packs add
  rows; death drops what the ape carried as a pile where it died, waking at its sleeping place, else the spawn, with
  full needs; the first night in the open hurts and does not kill on a temperate plain; each ape has its own journal
  [0047]. (also items-and-crafting.md)
- Four more calls [0047]: a dug block falls to the ground as a pile and is picked up by walking over it (against the
  recommendation of straight into the slots); a worn-out tool leaves nothing (its metal goes to a "worn away" row of
  the body's ledger); food has four groups (protein, vegetables and fruit together, dairy, carbohydrates), how they act
  being Claude's reading, whether a missing group should ever hurt is open; a known journal entry is exact, with the
  numbers of the ape's own try (left to Claude). (also items-and-crafting.md)
- The frame cap: play caps its frame rate at the screen's refresh rate; High is the default graphics preset [0028].
- A place is a body, latitude, longitude and height; compass and waypoints, creative's until survival earns them; the
  HUD's look: small letters in the font, one dark glass panel, little cubes in the hotbar, the world dimmed under a
  menu, rows moving in (all five proposals taken) [0030].
- The menus' look: "HUD brackets" (picked of three) [0023]. Bug-report keys: F9 [0023].
- Luna a fixed part of Terra, perfect eclipses, the 2 degree tilt, the wider totality (sun 0.95 of Luna), Luna's
  gravity from its radius, a 30 minute day, glow the night rather than move Luna, keep the stars true [0041].
  (also bodies-and-orbits.md, sky-weather-and-water.md)
- "Add a sprint mode": hold only, Left Ctrl, 1.5 times the forward walk (the numbers are calls) [0118]. Swimming
  "like Minecraft" [0118].
- Aiming at things: a click on the thing itself, left takes it, held right picks it up with the hand empty [0144].
- The journal keeps its event list but drops "unknown until done": every entry readable from the start, nothing
  hidden, noticed or unlocked by doing or seeing [0302, 2026-11-30]. The book ticks what an ape has done
  ("Add ticks", 2026-12-09) [0405].

## Movement

- Shared fixed-step physics in `crates/engine/src/phys.rs`, run by the server per tick and by the client per frame for
  its own player (prediction), the server's position winning [0007]. Radial gravity of ADR 0007 is replaced: every
  body pulls and the player has its own orientation (ADR 0024, see grid-and-planets.md / bodies-and-orbits.md).
- Walk 4.3 m/s (`phys::WALK`), the horizontal velocity is the wished one on the ground and in the air [0007]. Jump
  `phys::JUMP` 4.87 to 6.84 m/s so that it is 1.25 blocks on Terra at any planet size [0007, amended 0041, 0132].
  Terra's `world::G` is 19.62 m/s2; every body's pull follows it, Luna 3.7 times less [0132, 0041].
- The box is 0.6 x 0.6 x 1.8 m, eye 1.6 m (`WIDTH`, `HEIGHT`, `EYE`), aligned with the columns and layers of the face
  under the feet, tested exactly against every cell it overlaps in grid space (so a position the physics accepted
  stays free); cells past a face edge are found through space. Moved axis by axis in substeps of at most 0.25 m,
  each bisected to the first contact. Step-up climbs exactly one layer. The player's size in cells means its size in
  metres follows the grid [0007].
- Fixed step DT = 1/60 s on both sides, each carrying the leftover time; the same inputs give the same path at any
  frame or tick rate [0007].
- The server refuses a solid block in any cell a player's box overlaps [0007].
- Wire: the client sends `Input` (move, jump, look); the server steps it every tick until a `Move` (fly or teleport,
  taken as sent in creative). Numbered steps, replay and eased corrections: ADR 0019 (see multiplayer-saves-and-data.md)
  [0007]. `Move` is unchecked; survival must reject or limit it (open, with the operator role).
- A step carries the world time it was taken at (`Input::t`); the server steps it at that time when within two real
  seconds of its own clock (`phys::step_at`), and corrections replay each step at its own time [0023].
- The view's up stays the local up unless the look is straight up or down [0023].
- Creative flight: space twice within 0.3 s flies or lands; the wheel sets the speed (x1.25 a notch, up to
  `phys::FLY_MAX` 10,000 m/s); space rises, shift sinks. `Input.fly` and `Input.down` in the shared physics: no
  gravity, the box still collides, no step-up. The server zeroes `fly` for survival players [0023, amended 0073: the
  cap was 250 then 1 km/s].
- Teleports move the player at rest (`Server::put`); the client takes a correction of 2 m or more as one and looks
  the server's way, level [0023].
- C held zooms 3x (eased over about 0.1 s, the mouse 3x slower). Creative is `/playmode` only [0023].

### A fall goes on past a wall [0502, 2026-12-17]

- **Context:** a fall down a dug shaft stopped on its side (play-test, a shaft 345 m down on Callisto). A column's walls
  run to the body's centre, so they lean in as a box of fixed metres falls past them, and the pull leans off the radius
  by a tide; a box touching a wall (pressed into it, or left a hair off it by the bisected slide) met it a little lower,
  the vertical move stopped, and the stop counted as ground: the player stood on the wall's side.
- **Decision:** a fall stopped by a wall alone goes on from a hair aside (`phys::off_wall`: `LEAN` 0.01 of the fall
  plus `CONTACT`, along the grid's two lines or between them), and a wall the box touches is not ground. Only when the
  cell under the box's middle is not solid, so a standing player pays one look-up.
- **Consequences:** only away from a wall: a shift is taken only where the box, lifted `CONTACT` off the floor, meets
  something a hair the other way, so a box held on a floor's edge by half a millimetre stays on it. The walk's snag
  (`SKIM`) and step rules are unchanged. Tests: `phys::tests::a_fall_down_a_shaft_never_stops_on_its_walls`,
  `ground_stays_ground_where_a_fall_goes_past_walls` (floor, pressed against a wall, an edge down to 0.5 mm, landed on
  it, crouched at it, a slab, a rigid body: on the ground every one of 60 ticks).

### The third-person view on F5 [0208, 2026-11-25]
F5 (the action `person`, rebindable; the act `f5`) turns the view: first person, third person from behind, third
person from the front, first person again. The camera sits `CAM_REACH` 4 m from the eye along the look (behind it, or
ahead looking back), its up the eye's; a ray in 5 cm steps stops it 0.25 m short of the first solid block, so it never
looks through the ground. Only the camera moves: the aim, the dig and the place, what the server is sent, the body's
shadow and the held lamp stay the eye's; the world is streamed, heard and fogged from the camera. In third person the
hand, the held item and the HUD's block in hand are not drawn and the player's own figure is: the ape at rest, as
tall and as placed as its shadow's boxes (ADR 0119), turned to the look's heading; not drawn with the camera within
0.6 m of the eye. A spectator has no body (ADR 0202) and stays in first person whatever F5 says. The view is not kept
in the settings or the save: a session starts in first person. The crosshair stays in every view (in the back view it
is off the aim by the camera's 4 m).
Open: its head's pitch and what it holds. [amended 0209: the figure walks and the other players have figures]

### The players' looks and figures [0209, 2026-11-25]
A player is drawn as an ape of one of the **looks**: the models of `data/models` named `ape <species> <colour>`,
four species (gorilla, chimp, orangutan, mandrill) in five coats (brown, black, ginger, white, blue), painted by
`tools/paint_figures.py` on the plain ape's rig. A player's look is `looks::look_of(seed, name, n)`: a hash of the
universe's seed and the player's name over the looks in the order of their names, so it is as good as random, the
same on every client and at every visit, and another in another universe; no look is sent or saved (the server and
the wire were another writer's when this was made). With no looks in the data everyone is the plain `ape`.
The figures (in `run=play` only): every other player of the roster within 128 m is drawn in its look, and its shadow's boxes with it,
eased from where its figure was to where the newest roster puts it over `looks::SPAN` 1.1 s, a little over a roster, so a walker never stands in between (the
roster comes once a second, ADR 0117), a move of 30 m or more put, not walked. A figure plays `p.idle`, `p.walk`
or `p.run`, made by the walk maker (ADR 0053) from the `ape` row of `data/creatures.toml` at the player's own
walk and sprint speeds for the plain ape and every look; the clip's time is the metres walked over that speed, so
the feet do not slide; over 1.25 times the walk speed it runs; this player's own figure stands in the air or
flying. The bare arm of first person is the look's `arm_r`. `MAX_MQUADS` is 1 << 19 (8 MB) for the looks' quads.
Alternatives rejected: a tint in the shader over one model (colours outside the palette, ADR 0081; no species).
[amended 0212: the server keeps and sends the look, `/look` chooses one; near players are told ten times a second
with what they do; the head pitches, the arm swings and holds; the inventory shows the look]

### The figures live [0212, 2026-11-25]
The client's side of ADR 0212 (multiplayer-saves-and-data.md, "The players' looks kept by the server, and their
figures ten times a second"). A player's look is the one `ToClient::Looks` gives its id when this client has a
model of that name, else `look_of(seed, name)` as before (a server of before 0212, a look this build lacks). A
player a `ToClient::Near` told of in the last 0.5 s is eased to that message's place over `looks::NEAR_SPAN`
0.15 s (and keeps its walk a span more when the next is late) and the roster's older word of it is passed over; any other is the roster's, over 1.1 s, walking, its head
level. `looks::clip_at` by `Mover`'s bits: off the ground, or flying, the figure stands (`p.idle`); swimming (waist deep, not flying) with
its feet off the ground it lies forward 1.2 rad about its middle and kicks (`p.walk`, also at rest); on the ground
it idles, walks or runs by its speed as in 0209. The head turns about its neck by the look's pitch; the right arm
rises forward 1.4 rad at a swing's peak (`engine::hand`'s curve: once when `Mover::swing` changes, again and again
while it holds a dig; this player's own by its own swing); the item in hand (the roster's `hand`), when a model
has its name, stands in the right fist and turns with the arm. The inventory's figure is the player's look (every
look has its large picture).
The look is chosen on the page "Your ape" of the menu (2026-12-26, `ape.rs`), or by `/look`.
Open: a figure in space (between the bodies) is not drawn; the walk and run clips change phase once
at the change between them.

### A figure carries: the pack on its back, its hands before it (ADR 0599, 2026-12-23)
The developer (F9, 2026-12-23): "I cannot see the pack on my back [...] hold their arms a little bit less on the ground and a
bit curved in front of them [...] now u cannot see anything they are holding and everytwhing swings around a lot".
- **The pack** (basket, hide pack, frame pack) hangs on every figure's back as its item's own model, 1.15 times its item size
  (`models.rs` `pack_on`), its two straps on the look (`straps`; every pack shares one dressed look). Others see it:
  `net::Player::wear`'s fifth place is now the pack or the steam gear (`items::seen_worn`), no new `PROTOCOL`; a client of before
  draws a steam tank for it. Not drawn on one lying in bed.
- **The arms hang bent**: four more numbers of a `data/creatures.toml` row, `arm_ahead`, `arm_out`, `elbow_bend` (degrees) and
  `arm_swing` (of the legs' swing; 0.8 when left out). The ape's: 12 (from a body that leans 9), 3, 34 and 0.2 (first 4, 9, 44: "the arm placement on the
  models look weird", the developer the same day). The shoulder sits half a pixel inside the body's side in all 21 looks, and the
  elbow turns near the arm's back edge, so it opens no gap there.
- **A hand that holds something** is carried before the body, its arm along the side as an empty one's, and keeps a fifth of the
  walk's swing (`carry`). A tool or a torch is held by its handle, its head ahead, and itself leans 34 degrees out (`LEAN_OUT`; straight in a
  strike), so it is seen past the shoulder from behind; a gun or a drill points along
  the arm; a bucket hangs; a lump or a block lies on the palm (`in_fist`). A strike brings arm and tool ahead and down.
- **Blocks without a model** are now seen in others' hands and one's own from outside, as their cube: the nearest 16 kinds within 48 m.
Open: a corpse has no pack; the shadow is still of an ape with straight arms and no pack.

### Apes true to life, and how they move (ADR 0605, 2026-12-23)
The developer (F9, 2026-12-23): "Improve all ape models and animations actually". Shown three directions drawn and moving, they
chose "A: True to life" over big-headed characters and shaggy coats of loose locks (twice the boxes).
- **The looks** are drawn by `tools/paint_figures.py` (written anew; the old one was not in the repo): 43 to 49 painted boxes an ape,
  some turned, on the same ten parts. A chimp's ears and bare brow, a silverback's grey back and crest, an orangutan's cheek
  pads, beard and long arm hair, a mandrill's mane and ridged nose; hands with fingers and a thumb, feet with a big toe to
  the side. The plain `ape` stays as it was: the stand-in for a look this client lacks, and the shadow's boxes.
- **The motion**: four more numbers of a creature's row. `lean` and `run_lean` tip the body ahead over its hips, `twist` turns the
  shoulders against the legs, `roll` rocks it over the foot it stands on; legs and head stay upright under it (degrees; the
  ape's 9, 9, 7 and 5; none for the animals). The row's `run_lean` counts from a run by the row's own walking speed, 1.1 m/s, so a
  player's walk and sprint both lean 18. Standing, the weight goes from foot to foot.
- **Off the ground** (not flying, not swimming) a figure draws its knees up and its arms out (`creatures::air`, `looks::AIR`).
- **From clip to clip** a figure passes in 0.18 s, joint by joint (`models.rs` `Gait`, `between`), where it jumped; a change broken
  off goes on from the pose it had come to.
- A pack's straps follow a sloping back and chest (`straps`).
Open: one that sits still stands on its seat, as before; the shadow is still the plain ape's.

### The ground answers the feet: prints, kicked grains, ripples [0266, 2026-11-27]
The developer (2026-11-27) asked for more feedback from the world; "Ground reacts" second. At each of this player's
footsteps (`client::ground`, where its step sounds, once a 1.8 m stride): on a block whose sound family is dirt or
dust (sand, gravel, soil), or with snow in the feet's cell, two prints, left and right of the way walked half a stride
apart, drawn as the piles' contact shadows (`piles::shade`: a round darkening of the ground's albedo in whole texels,
lifted to the snow's top on snow, moved in from a cell's edge so it is never cut); the last 48 lie, each for 90 s,
then go at once (no fade: a fade needs `fs_shade` to take a strength, the renderer's lane). A sprint's step or a
landing on dust or bare dirt kicks up six grains of the block's own texels ("kick", data/effects.toml); a step wading
rings the water's top round the feet with droplets ("ripple"). Grass and rock take no print. An acts command
`yaw:deg` turns the body, so a filmed walk can be aimed. Open: only this player's own steps (other players' and the
animals' footfalls play from their clips, not this hook); prints are round, not foot-shaped; the ripple is droplets on
a ring, not a wave on the water's surface.

### The body felt through the eye: bob, sway, landing, shiver, breath [0263, 2026-11-27]
The developer (2026-11-27) asked for more feedback from the world and chose "Body reacts" first. The first-person
camera (never the eye: aim, digging, the shadow and the senses stay put) moves by `client::body`: a bob of 2.2 cm a
step and a sway of 1.2 cm a stride, both scaled by the speed over the ground (up to 1.6 times the walk's) and eased in
and out over an eighth of a second, the step's length growing as speed^0.6 as the figures' (0253); a dip on landing
from a fall faster than 3 m/s, 3 cm per m/s past that and at most 22 cm, brought back by a critically damped spring
of 11/s stepped exactly (the same at any frame rate); a tremor of up to 4 mm at about 16 Hz from -2 C felt down, full
at -13 C. Under 5 C felt a "breath" effect (data/effects.toml) puffs ahead of the mouth every 3.6 s standing, quicker
moving. A setting "Head bob and sway" (Display and Accessibility, 0 to 100 %, default 100) scales the camera's
motion, 0 holds it still. The speed is the eye's own travel since the last frame (one held against a wall goes
nowhere and does not bob). The body is stepped every frame of a played run, the camera moved only in first person,
not as a spectator. The developer (2026-11-27): no stamina; past 10 s of sprint the ape pants: the chest heaves the
camera 6 mm twice a second, a "pant" huff (data/sounds.toml) is heard each breath out and a breath shows with it in
the cold; rest wins the sprint's seconds back twice as fast as they came, and the pant eases out over 6 s. Breath,
shiver and pant need air on the body, a living ape and the head out of water (review: on Luna the felt temperature
is the ground's glow). Open: the breath shows the cold only where the felt temperature drops under 5 C (on Mars the
felt temperature still read 13 C in a test run, a separate matter).

### Players, animals and rovers bump into each other (ADR 0735, 2026-12-26)
Asked for by the developer as one of the fixes (rovers, players and animals passed through one another); how it feels is Claude's pick. Players and animals part
softly, at most 2 m/s, under a walk: nobody is held up by a friend in a doorway, and nobody is pushed off an edge of more than a block. A craft (`rover::KINDS`)
is solid to them and to other craft. From 4 m/s on one that drives into somebody throws them at 0.7 of its speed (at most 9 m/s): a player is not hurt, an
animal loses a point for every 3 m/s. Aboard a ship nobody bumps: its corridors are narrow and it moves. `engine::bump` holds the rule and `World::bumps` who is
there; the server and the player's own client step it alike, what differs is a correction as any other. The driver's client stops its craft at another
(`bump::halt`), the server one nobody drives. Neither the wire nor the save changes.
Alternatives rejected: solid players (a friend blocks a tunnel); a hit that hurts friends (names are unprotected and lag would decide it).

### Knees, elbows and a run that leaves the ground; rounder apes [0253, 2026-11-27]
The developer (2026-11-27): the figures should look better and their walk and run were too quick; chosen "knees and
new shapes". A creature row may name `knees` (a part under each leg) and `elbows` (a part under each arm), none or
one per leg/arm (checked). In `creatures::walk` the step grows with speed by Alexander's dynamic similarity
(stride ~ v^0.6 for a fixed leg and gravity), so the cadence no longer doubles with the speed; a knee folds while its
leg swings forward (35 degrees times the step's reach, at most 2.3), an elbow stays bent 20 degrees times the reach and
bends 40 % more on its forward swing, and past the walk-to-run speed (Froude 0.5: sqrt 2 times the row's walk) the body
rises between footfalls instead of dipping, the run's flight. The apes (`tools/paint_figures.py`) get a thigh and
shin, an upper arm and forearm (a pixel thicker above the joint, the lower part reaching into it so a bent joint
shows no gap), stepped shoulders and skull, small ears on the gorilla and mandrill, and fur shaded as one gradient
along each limb with its sides' outer pixels darker so the boxes read round. Cost: the twenty looks 166,540 quads
in all; docs/perf-debt.md. Open: the Studio's Fauna page has no pickers for knees and elbows yet (the row keeps
them); the foot slide at a sprint is still measured as if the foot were down half the cycle; the body's height jumps where the walk turns into a run (no blend), and a knee's parent is not checked to be its leg.

### Sitting on a chair [0216, 2026-11-25]
Bug 2026-11-25_20-00-56: the place button on a block whose row has `seat = true` (the chair) within `BENCH_REACH`
sits the player on it: the server holds the body at the seat (0.45 m over the cell's floor, `phys::SEAT_H`) with no
velocity, the eye 0.75 m over it (`phys::SEAT_EYE`), the look free; jump or shift (down) stands the player back where
they were before sitting. The server keeps the seat and tells the client (`ToClient::Seat`, a new last variant), which
predicts with the same `phys::sit`; the seat ends too when the chair is dug, the player is moved off it, or dies.
Not saved: a player who joins again stands. Open: the seated eye height and whether the ape is drawn sitting (it is
drawn standing at the seat; the figure's look is the renderer's).

### Shift gets out of every seat (ADR 0702, 2026-12-25)
The developer's call: "make it so shift also lets u get out of chairs and cockpit not right click". The crouch key (Shift, rebindable) gets out of
chairs, beds, pods, carts, cockpits, airship wheels, rovers and diving crafts; the place button gets out of none of them.
- A press gets out of a craft, not the key held (`getout`, `App::get_out`): a crouch begun before sitting down does nothing, and a press while a
  page, a drone or the photo camera has the keys is not the seat's.
- What Shift did at the controls is sprint's (Ctrl) there (`Settings::sinks`): sinking and landing, the gentle burn by hand, stopping a
  countdown, casting off downwards, diving. On the wire nothing changed: `Input::down` still sinks, `ToServer::Touch` on the cockpit still gets up.
- Between two worlds only that press gets the pilot up; the server no longer takes `Input::down` for it there.
- Alternative rejected: Shift gets out only where it had no other use. Then it would sink a ship over the ground and get you up in space.

### A copilot sees all the pilot sees and flies nothing (ADR 0740, 2026-12-26)

The developer asked for a seat that "cannot fly but can have 3rd person view and look at all the other tools and engine etc".
- A `copilot seat` is a part of its own (`Part::mate`), not a second cockpit: the ship check still wants exactly one of those. Any number of them may be aboard, on ships and
  airships; the one in it is a passenger to the flight (a `Berth`), never `Ship::pilot`.
- The server sends a copilot the pilot's own instruments, `Helm` with `mate` set, and the checklist. `at_controls` says who may see them, `Ship::pilot` alone who decides:
  every order to the ship is still taken from the pilot only, so an altered client flies nothing from this seat.
- The client asks `App::flies()` before any key or button that flies. The view from outside is F5's, as the pilot has it.
- What a copilot has and a pilot under way has not: the ship cut open while it flies, with the engines' thrust and the holes in the hull. It is on the place button, off until asked
  for, because the screen was to have less on it, not more.
- With the pilot gone the copilot keeps the instruments, and the ship does what any ship without a pilot does.

### A bed, and sleeping the hours chosen by vote [0287, 2026-11-28]
The developer's call: "a bed so you can sleep through the night", the hours chosen, more than half the players
voting yes on a server. The bed (block 251, `seat = true`): three plant fibre over three planks at a workbench.
The place button lies on it (the chair's seat, ADR 0216) and claims it as Home when there is room to stand on it,
no fire needed (`vitals::sleeping_place`). Lying there, `/sleep <hours>` (1 to 24, any player, not only an
operator) asks; the others are told and answer `/sleep yes`; once the yes votes of players still connected are
more than half of those connected (alone: at once), the world clock moves on that many hours (`/time add`'s path)
and everyone is told "slept N hours". One vote at a time; a new `/sleep` replaces it, and it ends when its asker leaves the bed.
Replaces: 0047's "a sleeping place does not skip the night" (needs.md).
Lain, not sat (the developer, 2026-11-28: "lie in it, as in Minecraft"): the row's `lie = true` makes the seat
point the head's end (`phys::seat_at`, `LIE_HEAD` 0.3 m from the middle toward the headboard, along the grid's i),
the eye `LIE_EYE` 0.18 m over the mattress (`phys::seat_eye`); lying down turns the look along the bed, head to
feet, and up, and it goes no lower than 20 degrees under the level. Every client draws a figure whose feet are at a
bed's seat point on its back along it (`looks::lain`, the swimmer's lean at -90 degrees): derived from the block,
nothing new on the wire. The third-person camera passes through seats. Open: a vote with its asker still lying
never runs out; the lying shadow is still the upright box.
Two cells long (the developer, 2026-11-28: "ofc beds are 2 blocks"): the bed item places a foot in the aimed cell
and a head one cell on, the way the grid's i or j nearest the player's look (`edit::facing`, the same on the client's
prediction and the server); refused when the head's cell is not free (air, no player, on the face). The halves are
rows 310-317, foot and head for four turns, each dropping "bed": a row's `turn` (quarter turns, `edit::TURNS`) turns
its model about the cell's floor middle and sets where its other half lies; `head` is the door's `above` under
another name, so `edit::partner`/`other_half` find either half and a dig, a fire or a fall takes both, one bed
dropped, as a door. Lain on from either half, the seat point is on the head half by its pillow and the ape lies
along both cells; it fits. A lone half (a crater took the other) is a one-cell bed: lain on in its own cell, dug for
a bed. Home and `/sleep` take any `lie` block. Bed 251 stays the item and an old save's one-cell bed, as it was.

### Sleeping is a time warp [0313, 2026-11-30]
The overseer's queue (2026-11-30): `/sleep` moved only the clock, so a night slept grew no crop, laid no snow and left
the air where it was. Once the vote passes the hours pass as a time warp over about 5 real seconds (`SLEEP_S`): the
warp that brings them in that time (8 hours: 120x), landed exactly on the hour (the last tick's warp cut to what is
left), then the warp before it back and "slept N hours" said to all. Everything that follows the warp follows the
night: crops by the world's time (bugs/2026-11-29_15-23-40), the snow, the live air (ADR 0310). Replaces 0287's jump of
the clock. Not saved (the warp is in no save): a save loaded mid-sleep wakes at 1x, the hours not all passed. A `/timewarp` in a sleep ends it at the warp asked, a `/time set` ends it at the warp before; a second sleep agreed in one starts over from then. Crops look once for every 10 s of the clock passed, so they grow by the world's time under any warp (they looked only when the clock hit a multiple, which a 120x sleep mostly skipped).
### Emotes and photo mode (ADR 0625, 2026-12-23)
The developer asked for waving, pointing and sitting that others see, and a photo mode without the interface; the numbers are
Claude's.
- Emotes: V held opens a wheel of three (Wave, Point, Sit). What a player does is one byte of bits (`net::gesture`), sent by the
  player (`ToServer::Gesture`) and passed on by the server with those near (`Mover::gesture`), never saved. The server drops the
  sitting of one who moves, floats, flies or rides, and everything of the dead. One arm waves (3 s) or points along the look
  (6 s), the left if the right holds something; sitting goes with either. A player on a chair, stool or bench sits there too.
- Photo mode (F6): the camera leaves the eyes, at most 6 m from the head and only where the head has a clear line to it, so it
  can look round a corner as F5's view can, but never through a wall. At a ship's helm it reaches as far as F5's view does. The world runs on, singleplayer
  too; the player stands still and is thrown out of it when hurt.
- F2 takes a screenshot anywhere, and the photo in photo mode: `screenshots/<UTC time>.png`, read back and written on a thread of
  its own, never over an older file.

Open: a sitter's shadow is the standing one pressed lower; riders of carts and cockpits still stand.

### A ping shows the others a place (ADR 0713, 2026-12-26)
A key (the one left of 1) shows everyone the block looked at, up to 512 m off (`PING_M`), for 12 s: a waypoint's tag and beam with the
pinger's name and the distance, a mark on the compass, a chime, and the pinger's arm pointing. The client says which block
(`ToServer::Ping`), the server passes it on to all (`ToClient::Ping`, half a second apart at least) and keeps nothing. One a player.
The waypoints' switch (K) leaves pings on. Key, time and reach are Claude's picks, not judged by the developer yet.
A ping on a ship under way is on the cell of the ship looked at (`PingAt::Ship`, its body and the cell) and goes along with it, between two
worlds too (2026-12-26: it used to stay behind, and was refused in space). It is gone when the ship lands and is blocks again.
The look at a ship's blocks, the outline, the marks of leaks and faults and the pings go by where the ship is drawn (`App::aim_bodies`,
`ship_cell`), up to a tick behind its newest place: 12 m at 250 m/s. Open: a block set at a build's low side within the 12 s numbers its cells
anew, and the ping stands a cell off.

### A waypoint is shared by giving a copy (ADR 0718, 2026-12-26)
"Share with friends" on a waypoint sends it (`ToServer::Share`: name, body, place in the body's frame, colour, icon) and the server passes it to
everyone else playing (`ToClient::Shared`), keeping nothing. It becomes each one's own, so one player's delete or rename never touches
another's list, and there is no question to answer: a waypoint is one click to delete. Within 1.5 m of one they have no
second is made; theirs is shown again. Who joins later does not get it. Nothing stops a changed client from filling the others'
lists. Copies, not one shared list, is Claude's pick, not judged by the developer yet.

### A blueprint is shared the same way (ADR 0722, 2026-12-26)
"Share" in the window gives the chosen blueprint or book to everyone playing (`ToServer::SharePlan`, `ToClient::SharedPlan`): a copy on top of
each one's own, not twice, 32,768 blocks at most in one go. The map and the window cover the cards, so both say themselves what the card says.

## Sprint

- Hold-only key "Sprint (hold)", default Left Ctrl, Keys > Moving, rebindable, `key.sprint=` in `settings.txt` [0118].
- Speed: the forward share of the walk times 1.5 (`phys::SPRINT`): 6.45 m/s straight ahead; strafe and back stay 4.3;
  a diagonal's forward share only. Applies walking (survival or creative), in the air too (a jump keeps the speed),
  with under 0.3 of the body in water. Not in creative flight, not dead (`vitals::still` clears it), not in a menu
  (keys are not held; losing the focus clears the held keys) [0118].
- `phys::step` returns whether the step sprinted (the sprint was applied and the body went a twentieth further than the
  walk's share would): a sprint into a wall, up a ledge or in deep water is none. Drain and the wider view go by it [0118].
- Drain: the walk's drain times 3 (`vitals::SPRINT_DRAIN`): 6x standing, a point every 15 s. No sprint at hunger 6 of 20
  or less (`vitals::SPRINT_FLOOR`) [0118].
- View: +8 degrees field of view, eased linearly over 0.15 s while the last predicted step sprinted. No reduce-motion
  setting exists, so it widens for everyone [0118].
- Wire: `Input::sprint` is `#[serde(skip)]` (so `Input`'s bytes are unchanged); `ToServer::Sprints { first, inputs:
  Vec<(Input, bool)> }` beside `Steps` and `ToServer::Sprint(Input, bool)` beside `Input`, appended at the end;
  `ToServer::steps` / `input` pick the new variant only when an input sprints; the server turns them back with the bit
  set (`ToServer::unpacked`) right after it logs the message, so the recorder writes the bit. Old recordings read as
  not sprinting [0118].
- The floor is exact: `You` carries the server's hunger to the bit after its last answered step; `vitals::gate`
  refuses the bit per step on both sides, the client predicting the server's hunger by `vitals::drained` / `rate`
  [0118].
- Bots: `sprint on` / `sprint off`; every `walk` after `on` sprints, and a `walk` looks at its target (pitch from the
  height difference). The soak's walkers set the bit on 30 % of inputs, drawn last. `acts=`: `key+:ControlLeft`.
  The state hash includes the pitch [0118].
- shortcut: a dig's hunger (`Vitals::dug`) is not predicted; a dig within a few steps of the floor can cost one
  correction [0118].
- A sprint pressed in the air speeds the air move too (no "began on the ground" state in `Player`) [0118].

### Crouch [0307, 2026-11-30]
The Down key (Shift, rebindable; the same key flies and swims down) held walking on the ground on land (under 0.3 of
the body in water, not flying; in the air the move stays whole) crouches (`phys::crouches`): the walk at `phys::CROUCH` 0.3 of its speed and no sprint; on the
ground, a level move whose box would have more than half a block (0.51 m) of air under it is not made (each of its
two parts apart, so it slides along an edge; tested where each part ended, the hair-high retry too), unless jumping; the client's eye eases 0.3 m lower (`CROUCH_EYE`).
Server-authoritative through `Input::down`, already on the wire: no wire or save change. The server's eye for reach,
breath and warmth stays at the standing height (0.3 m inside those margins). Others do not see it: `net::Player` has
no pose bit, a wire change left for later. Bots: `crouch on|off`, and a crouched walk does not jump at what stops it.
A recording where a player held Down walking replays differently (recordings are throwaway).
Open: a lower box to pass under 1.5 m gaps; the others seeing the crouch.

### A turned block goes down by the side clicked [0381, 2026-12-07]
`edit::facing` says how a single-cell place turns its block. A log runs out of the side it is clicked onto and stands on
a top or under a ceiling, Minecraft's rule; a shaft and a water wheel run out of the side clicked, and along the look on
a top; a bed's foot and a ladder turn by the look as before. A block row may be `lays` (its `turn` 0 along the grid's i,
1 along its j), which must drop its upright row (`blocks::Registry`'s check).
The player's client works the turn out and sends it: `ToServer::Edit` has `put: Option<u16>`, the turned block, which the
server takes only if `edit::turns_into` says the material held turns into it (PROTOCOL 0x7A_0003). The server's own copy
of the player can lie seconds behind, so a turn worked out there changed the block after it was seen placed
(bugs/2026-12-06_15-04-53). A step queue over a second long is worked off a step a tick faster (`QUEUE_LATE`).
Replaces: 0375's rule that the look decides a log and that the server turns it.

### Ladders [0307, 2026-11-30]
A block row may be `climb` (data/blocks.toml): `ladder` (318, turn 0, the item) and its three turned twins `ladder 1`
to `ladder 3` (319 to 321, `drops = "ladder"`), not solid, cut out, drawn by the `ladder` model (two stick rails and
five rungs at the cell's +z, laid along the row's `turn`). A place turns it to face the look (`edit::facing`, as the
bed), so its rungs lie against the wall ahead. A box overlapping a climb cell walking (`phys::on_ladder`) does not
fall: the down key moves it down at `phys::LADDER` 2 m/s, else forward or jump up at 2 m/s, else it holds still
(no buoyancy on it in shallow water); the walk is unchanged, so the wall stops it and forward climbs, and at the top the climb carries it over onto the
wall. A crouch's edge lets it step off onto a ladder below. Recipe: seven sticks `S S / SSS / S S` at the workbench
make three. Burns as wood (30 s, 0.1). No wire or save change beyond the new ids.
Climbing goes by the cell, not the facing: forward anywhere in a ladder's cell climbs, and ladders need no wall
(a free-standing column climbs), as Minecraft's without its support rule.
Open: climbing sounds; a ladder held by its wall (`hangs`-like, without the torch's lean) so it falls when the wall
goes; climbing only facing the ladder.

## Swimming

All in `phys::step`, shared by server and prediction; no new field, message or save change [0118].

- Wading (on the bottom, head out): walk at `WALK * (1 - sub / 2)`, jumps as on land; a sprint still sprints under 0.3
  of the body in. Floating (head out, no stroke): buoyancy holds 0.8 of the body under, jump swims up at 2 m/s, the down
  key dives at 2 m/s [0118, building on ADR 0020].
- Under: feet more than `HEIGHT + UNDER` (2.0 m) under, no stroke, with hysteresis (a sinking body stays under to 1.9
  m, a rising one leaves at 2.1 m): no gravity; velocity eases at `WATER_EASE` to the look's way, pitch included, at
  `SWIM_SLOW` plus `SWIM` up on jump, down on the down key (Shift, "Fly down, swim down"), else up at `RISE`. A body
  under never stands: along the bed it swims too, so its gait is the swim [ADR 0459, 2026-12-12: the developer, "i walk
  underground not swim", in a river 2.6 m deep. Before, it sank at 0.6 m/s to the bed and strode along it; with a river's
  bed some 2 m down that was all the swimming there was].
- Stroke: sprint and forward with more than `STROKE_SUB` (0.6) of the body in (0.5 once swimming fast, off the ground):
  the velocity eases to the look, pitch included, at `SWIM_FAST`; strafe at `SWIM_SLOW`, the two together clamped to
  `SWIM_FAST`; at the surface the rise is clipped at the float line.
- Climbing out: jump held (or a stroke) in real water near the surface, look not down (pitch over -0.3), a wall ahead
  at the feet whose top is at or over the surface with room to stand within 1.5 m: up at least 2 m/s, at a ledge `CLIMB`
  6 m/s. Elsewhere a stroke slides along a wall; in a puddle jump is the old jump.
- Constants (each one in `phys.rs`, taste calls): `RISE` 0.6 m/s, `SWIM` 2 m/s, `SWIM_FAST` 4 m/s, `SWIM_SLOW` 2.15 m/s
  (`WALK / 2`), `WATER_EASE` 4 /s, `UNDER` 0.2 m, `STROKE_SUB` 0.6, `CLIMB` 6 m/s.
- A stroke that moved along the look is a sprint (drains the sprint's rate); a stroke against a wall does not. At the
  floor the server refuses the bit and the body swims slowly. Creative walking swims as survival (no hunger).
- `Input.down` is read only in flight, under water and floating with 0.3 of the body in. The camera stays upright (no
  prone view, roll or bob); a prone pose for other players is a later model step.
- Known: the client's water levels can lag the server's by up to a tick while water flows, so near a moving surface a
  step's mode, `sprinted` and hunger drain can differ for a step; the next `You` reconciles it.
- Recordings: a recording whose players went under water, swam at a wall with jump or held down while floating replays
  differently from the first such step on; others replay to the same hashes.
  The same again for one recorded before 2026-12-12 whose players went under [ADR 0459].

## Building like Lay of the Land

- Shape tools (the box: block, brush, line, wall, floor; the cylinder; the cone): pick a shape, set a size, a ghost
  shows it, a click digs or fills it. Shapes go on the wire as shapes (ADR 0014) and the shared rule decides their cells
  [0017].
- Bare hands dig and place single blocks. The build hammer places shapes: right-drag; B cycles box, cylinder, cone (was
  Q, moved by ADR 0024 [0017, amended 0024]); a box spans the drag; a cylinder or cone is centred where the press was
  with the drag as radius and grows up from the ground; the wheel sets its height in blocks (8 by default) while the
  hammer holds one; white ghost for where, green while dragging; digging stays one block. The 1 m brush stays in the
  engine (`edit::brush`) for later tools [0017, 0036].
- Aim 8 m (the client aims; ADR 0144 for things). Hotbar: nine slots, held counts in survival, a gold strip in creative
  [0017].
- World physics (loose blocks fall and slide, unsupported builds collapse) and blueprints (capture a volume, name it,
  paste it, materials from storage) were decided yes; they are built as their own systems (ADR 0079 etc., see
  mining-and-digging.md / items-and-crafting.md). Terrain sculpting: no [0017].
- The server accepts any shape from anyone like the creative switch; it checks for a hammer once items exist [0017].
- `acts=` scripts the same inputs, e.g. `acts="1:c,2:h,2.2:b,3:R,3.1:m:-200:0,4:r"` [0017].

## Health, hunger and impact

- Server's, per player (`engine::vitals::Vitals`, stepped in `server::live`): health and hunger 0 to 20 points, ten
  segments on the HUD, a half segment a point. Kept in the save; sent to the owning client only
  (`ToClient::Vitals`) when what the HUD shows changes; the client only draws them [0040].
- Impact: `vitals::impact` reads each physics step from its two ends, no change to `phys.rs`: the part of the velocity
  pointing into what the step did not move (or the floor took away on a landing) is stopped, and the impact is the speed
  lost along it against the motion the body came in with. Pressing a wall or turning on the floor loses nothing; only
  what is lost along the body's up counts when turning in the landing step. Points = v^2 / (2 G) - 3, rounded, with G
  Terra's surface pull (`phys::G`): a point per metre of a Terra fall after 3 m free. With G = 19.62 the free landing
  is 10.8 m/s and 30 m/s kills from full [0040, 0132]. A weaker pull lands slower and is hurt less. Landing in water
  costs nothing [0040].
- Hunger falls by 20 in one game day (1800 s) standing, twice as fast walking, 0.05 per block dug, counted per physics
  step the player itself takes (a time warp starves nobody). Above 14 hunger health returns a point per 8 s; at 0 it
  goes a point per 10 s, to death ("<name> starved") [0040, 0041, 0210].
- Breath, one condition with three causes: `vitals::Breath` (0 to 20, a fraction kept) fed one `Option<Choke>` a step
  (`Buried`, `Water`, `Space`). The server judges the eye (`pos + up * EYE`): a solid block is `Buried`, else water over
  it (`World::water_surface`) is `Water`, else more than `AIR_TOP_M` (1,500 m, `world::AIR_TOP_M`, the height where the
  client's sky already thins the air to nothing) over the nearest body that has air (`Frames::over_air`) is `Space`.
  Luna has no air, so a survival ape on Luna runs out of air [0146, building on 0079's buried breath].
- Lengths: buried 10 s, water and space 30 s; then a point of health a second (`CHOKE`) to death ("<name> was buried",
  "<name> drowned", "<name> ran out of air"). Air restores none to full in 2 s and the second's count starts again
  (replaces ADR 0079's instant reset). Creative and a respawn reset it to full. Not saved (lives in the server's
  `Client`, a load starts full); not in the state hash [0146].
- Wire: `ToClient::Vitals { health, hunger, breath: u8 (whole points, rounded up), dead }`, sent when it
  changes [0146, one need]. The breath HUD pane over health's, on the left, only while the breath is under 20; F3's Player
  section shows it; the run JSON's `vitals` and bots' `report` carry it as a third number [0146, one need].
- Creative has neither need: nothing drains, nothing hurts (creative flight is immune), the bars are not drawn [0040].
  Survival shows the bars instead of the word SURVIVAL over the hotbar [0040].
- Until food exists: `/heal`, `/feed [points]` (`/feed 0` empties hunger), `/hurt <points>` (survival only) [0040].
- The overlay (`hud::vitals`): two panes of the HUD's glass over the hotbar, health left, hunger right, 32 px high,
  smooth bars as above; a lost point flashes white for 0.6 s; health at 4 or less pulses and turns its corners the
  warning colour; empty hunger is outlined in it. Follows the interface scale and high contrast. F3's Player group has
  Health and Hunger; a play run's JSON has `vitals`. The signs are drawn by `tools/hud_icons.py` [0040].
- Sound `hurt` in `data/sounds.toml`, played when the client's own health drops [0040].
- Bots that die respawn at once; the soak's bots switch survival and creative at random [0040].
- Open: a sideways impact cannot hurt in survival today; a ceiling never hurts; leaving creative in mid-flight keeps the
  speed; the server trusts a changed client (it can dodge an impact by asking for a move) until it has roles [0040].

### Eating [0210, 2026-11-25]
- An item's row in `data/items.toml` may say `feeds = n`: the hunger points one fills (0 to 20; 0 or left out is not
  food; a row over 20 is refused). The first foods are what lies on the ground: berries 2, mushroom 3 (raw forage
  feeds little, needs.md "Food"; to tune in play).
- The place button with a food in hand eats one (`play::food_in_hand`, after a block's window, a pick-up and
  a bed in the use button's order, before the bucket, knapping and a place). `ToServer::Eat`, appended to the enum:
  the server eats one of the hand's slot when alive, in survival, the item feeds and hunger is under full; else
  nothing. Hunger rises by `feeds`, to full at most; the items' ledger counts the one eaten. Answered by the usual
  `Vitals` and `Inventory`. Bots: `eat`; the soak's bots eat at random and are given berries.
- With food in the world empty hunger takes health a point per 10 s to death, "<name> starved" (the shortcut of 0040
  is gone).
- Alternatives rejected: a friend's draft (2026-11-25: 0-100 float vitals, its own journal and death cost, Rust-coded
  berry spawns) duplicated `Vitals`, the data journal and the clutter that already lays berries.
- Open: food groups, spoiling, cooking doubling `feeds`, a sound and a bite's animation, the journal's first meal; the creatures that give meat (the next step: hurting animals). Known: a save
  from before 0210 left starving at the old floor (hunger 0, health 1) dies about 10 s after the load unless it eats;
  a food eaten at 19.9 hunger is spent for 0.1 point, and a right click at full hunger does nothing, unsaid.

### One need: hunger; nothing drinks [0309, 2026-11-30]
- Context: thirst (0145) drank from fresh water in reach, its water taken from the world (0246), and was carried in a
  pouch or boiled from the sea in a pot still (0294). The developer's call (2026-11-30): fold drinking into food.
- Decision: there is no thirst. `Vitals` holds health and hunger; `ToClient::Vitals` is `{ health, hunger, breath,
  dead }`; the HUD draws two bars and no drop; F3, the run JSON's and the bots' `vitals` are [health, hunger, breath].
  Nothing drinks: the use button on water does nothing with an empty hand, `ToServer::Drink` and the bots' `drink` are
  gone, `/thirst` is gone. The water pouch, the pot still, the unfired and the fired clay pot and the damp fibre are
  deleted with their recipes, pictures, models and the `holds`-for-drinking, `drink` and `quenches` fields (the still
  was the clay pot's only use). The copper bucket is untouched; a melt's `leaves` stays as a general feature.
- Old saves load: a save's thirst value is read and dropped (the save keeps its old layout on disk, `OnDisk`), and a
  slot or chest holding a deleted item comes back empty (`items::DELETED`, tested).
- Heat still matters without thirst: body core temperature (0296) harms over 40 C on its own; thirst's drain never
  depended on heat.
- Consequences: `ToServer::Drink` removed shifts the postcard tags of the variants after it, so recordings made before
  do not replay. The sea's salt (`World::salt`) stays for the look-at panel's "Sea water".

### Body temperature: a core that follows the felt one, on a gauge [0296, 2026-11-29]
- The developer's call: a body temperature like Tough As Nails', a gauge over the hotbar and harm at the extremes.
- `vitals::Core` is the server's per survival player, saved by the player's name as the breath and the dose are (`Save::taken`, [draft, 2026-12-25]). The server
  works out the felt temperature at the eye (`World::felt`, all rays) every `net::AIR_EVERY` ticks, the players
  spread over them; each physics step the core moves by `CHILL` 8e-4 C/s a degree under needs.md's bare band (10 to
  30 C felt) or `HEAT` 1.3e-3 a degree over, plus `BACK` 0.005 of its gap to 37 a second, so it settles where they
  balance (felt 0 C: 35.4, -10 C: 33.8, 45 C: 40.9) in a few minutes. Under 35 C or over 40 C a point of health goes
  every 5 s, to "froze to death" or "died of heat stroke". Creative and a respawn hold it at 37.
- `ToClient::Vitals` gains `core: i16`, tenths of a degree (the wire's Vitals changed: client and server together).
- The HUD (the developer: "Tough As Nails' indicator does not look like that", so one round sign as theirs): a
  16-pixel picture of our own, 2 px a pixel, centred over the vitals' panes, by level (`hud::core_level`): a
  snowflake under 35 C, a pale blue orb to 36.5, a grey one to 37.5, an amber one to 40, a flame over 40; it
  flashes white for 0.6 s when the level changes and shakes while icy or hot. A word stands left of it unless it is
  grey (`hud::core_word`: Freezing, Cold, Warm, Overheated) [draft, 2026-12-26]. No number on the HUD (F3 has none
  either yet); the first look (a pane with bands, a needle, the value and an arrow) is gone.
- Replaces: needs.md's "Warmth is not a bar" (now a gauge) and its cold-drains-hunger effect (not built).
- Open: clothes and fire widening the band; water and wind chill; sprinting warming; hunger as its cost;
  the core in a save; the felt rays' cost on the server (`docs/perf-debt.md`).

### Clothes against the cold: fibre and leather, four slots [0298, 2026-11-29]
- The developer's call: clothes to protect from the weather, of fibre and of leather: a cap, a shirt or chestpiece,
  pants and boots.
- Four worn slots after the grid's cells (`items::WEAR_AT` = 64, `WEAR` head, chest, legs, feet; `SLOTS` 68). A slot
  takes only an item whose `wear` names its part (`ape_fits`); a save of 64 slots loads with none worn. They are
  real slots: moves, the ledger and a death's piles see them; `give`, `count` and the grid's put-away do not.
- An item's `warmth` (C) lowers the cold end of the comfortable band (`vitals::COMFORT` 10 C) while worn
  (`items::warmth`, the server each physics step): the fibre set 1 + 2.5 + 1.5 + 1 = 6, the leather set 2 + 5 + 3 +
  2 = 12 (felt -10 C in leather settles at 35.7 C, safe). The hot end does not move.
- Hide: a killed animal leaves half its meat, rounded down, as hide (a deer 2, a hare none). Leather: a hide under any
  knife (until 2026-12-24 the flint one alone) (kept, worn a use), by hand, makes 2. Recipes (data/recipes.toml): cap `RRR / R R`, shirt or
  chestpiece `R R / RRR / RRR`, pants `RRR / R R / R R` at the workbench, boots `R R / R R` by hand.
- The inventory: a 2 x 2 under the ape headed Clothes, an empty slot naming its part, the warmth beside it;
  shift-click sends clothes to their bare part.
- Open: clothes on the figure (the ape's picture and the world's models); wet clothes and wind; heat (light
  clothes for shade, heavy ones worse in the heat); wear and tear; a creature's own `hide` row.

### Clothes shown on the figure [0300, 2026-11-29]
- The developer's call: "make it so clothes show".
- `net::Player` gains `wear: [u16; 4]`, the item in each clothes slot (0 none), sent with the roster as the held
  item is: once a second and at once on a change (the wire's Player changed: client and server together).
- The client dresses a look (`models::dress`): over each part a piece covers, a box a pixel out on every side from
  each of the part's painted boxes, painted in its cloth (fibre a straw weave, leather a mottled brown with stitched
  edges) in strips under the look's own painting. The cap covers the top third of the head's boxes that reach its
  top (not the muzzle or ears), the shirt or chestpiece the body and upper arms, the pants the thighs and the shins'
  upper 55 %, the boots the shins' lower 45 %. Any species' look fits, as the boxes come from its own.
- A dressed look is a model of its own (`<look> dressed <ids>`), made once on a worker thread when first asked
  (the look undressed until then) and put after the model buffer's quads in use; a reload of the models drops them,
  to be made again. The player's own figure (F5, the inventory's picture, the arm in first person) and every other
  player's are drawn dressed.
- Open: cloth that hangs or moves. (Done since: a picture per item in its slot, a painted model per piece by `tools/paint_clothes.py`, seen front-on.)
  made in the Studio instead of boxes from the look's.

## A world's own rules (ADR 0743, 2026-12-26)

- A world keeps rules of its own that make it easier (`engine::rules`, a bit each; save part `rules`): who dies keeps everything it carried, hunger
  stays full, a hard landing hurts nobody. All are off in a new world, so the game is as it was unless someone turns one on. Esc, "World rules";
  anyone on singleplayer's server, an operator's where there are roles; everyone is told who changed what
  [the page and the three rules are Claude's, for the developer to judge].

## Death and what it costs

- At 0 health the server keeps the cause ("ape hit the ground at 24 m/s", "a wall", "a ceiling"), tells everyone in
  chat, steps the player with an input that moves nothing (`vitals::still`, the client does the same), refuses its
  edits, bucket, moves and `/goto`. The client opens the death screen (`Menu::Dead`): the cause, Respawn and To the
  title; Esc does not close it. A dead player who leaves is dead when it comes back [0040].
- `ToServer::Respawn`: at the sleeping place, else Terra's spawn, full health and needs [0047, 0148]. The inventory is
  not kept: everything carried is laid as a pile where the body lies (`Server::lay`), at the respawn, not the moment of
  death (ADR 0074's piles) [0148, replaces 0040's kept inventory]. Out of a block it goes upwards; in water it falls
  to the bed; in the air at most `FALL` (64) layers, so a death in the air or space leaves a floating pile. The items'
  ledger holds: nothing lost or made. Anyone may take from it. Nothing despawns [0148, 0047].
- The server keeps two marks per player (`save::Marks`: the death pile's cell list, the sleeping place) and sends
  `ToClient::Marks { death, home }` (message tag 21, appended last, pinned by a test). The client draws them beside its
  waypoints [0148].
- Death mark: the cells the death's things went into, lowest first; a cell leaves the list once its pile is gone (a pile
  laid there later does not bring it back); the mark goes when the list is empty; when a pile falls or is lifted
  (`resettle`) its cells move with it in every player's list. Only the last death that laid anything is marked. The
  client gets the lowest cell, drawn as a "Death" waypoint, bone white, plus icon, visible from any body [0148].
- Sleeping place: a bed of leaves (any `* leaves` block) with a torch in one of the 26 cells around it and room to stand
  on it; the two cells over the bed hold no block and the eye of an ape standing on it is out of water. The cooking fire
  (needs step 4) joins `vitals::sleeping_place` when it comes. Claimed by the use button (right click) with an empty
  hand, last in the button's order, within reach and with nothing solid on the straight line from the eye to where the
  ape would stand (a line, not the server's aim, since the server holds the look a tick behind). No sleep and no night
  skipped (a shared world has one clock). Answers "you will wake here" or "no sleeping place: ..."; the HUD shows a
  green "Home" waypoint. A respawn wakes the ape with its feet on the bed (`vitals::wake_at`) while it qualifies; else
  Terra's spawn and Home is forgotten. Works on Luna; two players may share a bed [0148].
- Creative loses nothing: it cannot die (`/hurt` refused, breath reset), so it leaves no pile [0148].
- A workbench's grid goes into the ape's pack at death (`uncraft`); a crucible's slots stay the crucible's (death only
  closes its window); no item on a cursor on the server. An ape that leaves while dead keeps its things in the save with
  its name and lays them when it returns and respawns [0148].
- Save version 18 keeps both marks; 17 and older load with neither [0148].
- Old clients cannot join a new server (and the reverse): `Vitals` gained fields and `Marks`, `Events`, `Journal` are
  new messages, and the protocol has no version; the friends' client is updated with the deploy (ADR 0130) [0145, 0146,
  0148, 0149, 0150].
- Open: rooms and habitats as sleeping places; the globe map's view of the marks; a waypoint shared in chat; effects and
  sounds at a death or its pile (a shortcut names the journal events that should raise them) [0148].
- Open (the first night, a design call, unbuilt in 0047): cold on the first night in the open drains hunger faster and
  costs some health on a temperate plain, a fire or cave makes it free, the poles and high ranges kill at any hour. A
  scripted bot's first night is its test [0047].

## Carrying

- The ape starts with the hotbar's 9 slots; worn gear adds rows: a woven basket 9, a hide pack 18, a frame pack 27.
  Stacks are Minecraft's (64 by default) [0047]. (also items-and-crafting.md)
- A dug block falls to the ground as a pile and is picked up by walking over it; a dug shape gathers its drops into
  few piles. A worn-out tool leaves nothing; its metal goes to a "worn away" ledger row [0047].
- Food has four groups; a variety reward with no penalty is only proposed (`needs.md`); whether a missing group hurts
  is open [0047].
- Open: warmth tuned against one sentence, the sleeping place a thing to claim [0047].

## Aiming at things

- The client aims, the server checks what it is named (as for a dig); no wire change. `clutter::aim_thing` (engine,
  beside `edit::aim`) walks the cells as `edit::aim` does and in each air cell with a not-taken pick-up (`pickup_at`)
  tests the thing's own faces as drawn (`clutter::thing_faces`, turned and set as shader_models.wgsl `still_local`
  does); a miss goes on to the block behind [0144, amending 0082].
- A thing is aimed at only when a click would take it (not with the bucket in hand, not when its items do not fit, not
  when its take is on its way) [0144].
- With no button held the aimed thing's face edges take the block outline's place (`hud::thing_ghost`) [0144].
- Left click takes it at once, whatever is in hand. Right click held `PICK_HOLD` 0.3 s on the same thing picks it up only
  with the hand empty (no hotbar item, hammer or bucket); looking off, letting go or taking something cancels. With
  anything in hand right click does what it did (place, strike, pour, open a window). Both send `ToServer::Take {
  seq, at }`; one click one take [0144].
- The frame thread asks only height tiles already built (`Body::tile_if_built`); `Body::tile` is for workers and the
  server [0144]. The server checks `Take` by reach, that one lies in the named cell, not taken, fits [0144, 0082].
- shortcut: a face reaching over its cell's side is hit only from within its cell [0144].
- Open: whether right click should also gather by sweeping while held; thinner outline for tiny things [0144].

### Felt temperature, and the look-at panel names fluids with heat and hardness [0199, 2026-11-24]
`World::felt(point, live)` (engine `world/felt.rs`) is the temperature felt at a point: the operative temperature
(ASHRAE 55, ISO 7726). The air there is `Ground::air` (above ground the weather's live `Air.temp` the server sends,
else the baked climate with the season and the hour; under ground the rock's blended in with depth). The mean radiant
temperature is a globe's (ISO 7726: a small sphere, a standing body) by rays: `RAYS` 384 directions evenly over the
sphere (a Fibonacci lattice fixed in the world's frame, so a still eye's value is still), each marched cell to cell (the
grid taken as straight over a centimetre to find the next wall: each cell looked at once) out to `RAY_REACH` 48 m or
`RAY_CELLS` 96 cells. A ray stops at the first block that is solid and opaque (it sees the surroundings: nothing) or
at the first cell holding a glowing fluid (a crater's lake or stored lava), which it sees at its row's `heat.surface`
where it has one (lava 375 C: a crust with hot cracks, a flux near 10 kW/m2), else at the fluid's own temperature;
water, glass, leaves and plants let it through. T_mrt^4 = T_s^4 + (1/N) sum over hits of eps (T_hit^4 - T_s^4), T_s
the air's: view factors, what hides what, a hemisphere's 0.5 and a sum at or under 1 follow from the count, with no
clamp and no cosine. felt = (h_c T_air + h_r T_mrt) / (h_c + h_r), h_r = 4 eps sigma T_m^3 at the mean of the two
(eps 0.95), h_c 3.1 W/m2K (a person at rest in still air, ASHRAE Fundamentals ch. 9). In a glowing fluid (an eye in
lava) felt is the fluid's own temperature, not its crust's. On a body without air T_s is the ground's temperature at the
surface under the point, h_c is 0 and felt is T_mrt. That ground (2026-11-25, bug 2026-11-25_20-10-39: Luna read a
fixed 15 C, `liquid::AMBIENT` for want of a map) is the dust's balance with the sun (`World::dust_temp`): (1 - 0.12)
S cos z = 0.95 sigma T^4 over a night of 95 K (the Moon's albedo, emissivity and equatorial night), S 1361 W/m2 over the
square of the distance in the home's; about 113 C under the sun, -178 C at night. The rock under the top cell, with no
map's heat, is the day's mean of it there (the rest state of conduction). A live crater's lake wins where hotter; a map's climate
is never maxed in, so it puts no floor under the night. Open: a hill's shade and Terra over the sun are not asked; one night temperature for all. Sources add up by what they fill of the view: 2 columns beside a stream of lava 1 wide and 10 long about 52 C
by hand (F 0.042, 16 of 384 rays; by rays 46 to 48 C along it), half a metre over a floor of lava filling the lower
half of the view 270.6 C mean radiant by hand (by rays 264.0 C, the planet's curve taking the floor's far
edge under the rays nearest the horizon); the air over lava is the cell's own (no plume yet). Fire (0191) adds its cells as hits in the one
marked place once it is built.
The client marches the rays a few a frame (`World::march`: whole rays while the cells looked at stay within
`FRAME_PROBES` 400 a frame, a set in a few dozen frames), only in run=play where the HUD shows it, and works the value
out from the last whole set every `SENSE_S` 0.25 s; a set begun more than 8 m from the eye is begun again, and one from
more than 32 m forgotten (after a teleport or at the spawn the value is the air's alone until a set is whole). A
benchmark run marches none in its frames: its JSON's `felt` and `look` are worked out once at its end, all rays at once
(`World::felt`); a bot's `report` likewise.
The HUD shows it after the compass line's place text as `12.4 °C` (the HUD font's degree sign is the cell after '~', glyph 127, `hud::DEGREE`); F3's World group a
`Felt` row (the air and the mean radiant temperature); the run's JSON `"felt":{temp,air,mrt}` and `"look":{name,note}`;
a bot's `report` `"felt"`.
The look-at panel's lines are made again in the frame the aimed cell or its block changes (`edit::aim`, every frame as
before), else every `SENSE_S`, name and note together, so the panel follows the crosshair and never shows one target's
name with another's note. Its target is `edit::look`: `edit::aim`'s walk that stops also at the first step into a fluid other
than the one the eye is in (the sea, a river, a lake, a crater's lava, stored water, lava, oil). A block's lines: its
name; its temperature (in the generated ground under its top cell the rock's `rest_heat`, the top cell and what is
over it the air's there; a fluid's frozen block at most its freeze point), `hardness` and `tool` of its
`data/blocks.toml` row, light and metal. A fluid's: its row's name (`Sea water` where `World::salt`), its own
temperature (water by its place, not under its freeze point; generated fluid by `rest_heat`, a lake's lava its
chamber's 1150 C, not its crust's; stored lava and oil at the node's heat where kept, else the row's pour heat) and its
depth (none for a crater's lake, whose lava runs on down its conduit).
No wire change: a client keeps no node's heat, so stored lava reads its pour heat until it freezes.
- shortcut: a wall blocks all radiant heat and passes none by conduction, until blocks' rows carry conductivity, heat
  capacity and emissivity (the gases-and-fire step: insulation, rooms holding heat).
- shortcut: a hot surface beyond 48 m is not seen: a crater's lake beyond it adds about 2 C (17 C felt at 60 m from a
  lake's edge by the lake rule before rays, air 15 C).
Open: a message for the looked-at node's heat if the pour heat misleads; the felt value feeding body temperature.

### The felt rays place a point every 4 m, not twice a cell [0541, 2026-12-21]
A ray's stretches of 4 m (`LEG`, `World::ray`) are taken as straight in the grid between their two placed ends: placing a
point (`grid_at`) is 160 ns, a block's look-up some 20. Off by at most 0.04 of a column. Each step is placed as before in a stretch over a
face's edge, within 64 m of a body's middle, and by a cube corner (a twelfth of a face both ways, 3 % of the ground: the warp
bends there, up to 1.6 columns a stretch). The rays meet what they met (tests, against placing every step); a cell only grazed
may be passed by. Server, 50 players: 3.06 -> 1.81 ms a tick on the soak's 256 planet (the tick 16.5 -> 15.2), 2.66 -> 1.98 on 6144 (22.8 -> 22.1), each soak's end the same to its hash.
Not kept (measured the same day): a table a thread of generated blocks asked for lately (branch `block-memo`), under and with
the physics: 1 % of the tick.

### An open fire radiates a third of its heat release [0471, 2026-12-15]
The felt temperature's rays see a burning open furnace's cell at its `top` with an emissivity of
`RADIANT_FRACTION` (0.3, a wood fire's share of its heat release that leaves as light, SFPE/Tewarson) x its `hrr` over
`FLAME_AREA` (5 m2, a cell's top and four sides) x sigma T^4, at most `FLAME_EPS` 0.3; so a fire radiates no more than
a third of what it burns. At `FLAME_EPS` the 20 kW campfire sent out 50 kW of light and working 1.6 m from it read 43 C
felt in 10 C air, heat stroke within 7 minutes (the developer, 2026-12-15). Now (eye 1.6 m up, air 10 C): 0.5 m 24 C,
1 m 19 C, 1.6 m 15 C, 3 m 11.5 C felt; no harm by its light. (These before the amendment below; the eye's numbers.) The near gas's warm air (0303) adds little at the eye, as expected: the fire's 14 kW that do
not leave as light rise in a plume about 0.3 m wide (Heskestad: some 150 K over the air a metre above the fire, the air's
own a metre beside it). A cell of spreading fire is held to the same rule by its `fire::HRR` (500 kW, a fully involved
cubic metre of wood): 150 kW of light, under the `FLAME_EPS` cap, so it reads as before (eye 1.6 m up, air 10 C, ten
minutes: 1 m 116 C felt and 2 m 59 C, both deadly; 4 m 23 C and 8 m 10 C, harmless). An open furnace that burns
nothing (`hrr` 0) is no flame to the rays.
- shortcut: the felt temperature is one point's (the body's middle since the amendment below); legs at a flame's edge are not hurt by its light, only feet in it and the
  plume over it.
- Standing next to a fire keeps an ape warm in the cold, as a real one does (the developer, 2026-12-15): a bare ape 1 m
  from a campfire in a hard frost holds its core, by the fire's real heat (its size, radiation and the warm air by it),
  not by an exaggeration; 1.6 m from it in mild air is never a stroke.
- Why it did not, by real numbers (amended 2026-12-15): the rays' model was faithful. A point source of radiant power
  chi_r Q gives q = chi_r Q / (4 pi R^2) on a surface facing it; 20 kW at chi_r 0.3 is 0.48 kW/m2 at 1 m, and a body takes
  ERF = alpha f_eff f_p q (0.95 x 0.725 x 0.3, ASHRAE Fundamentals ch. 9), about 100 W/m2, an operative rise of
  ERF / (h_c + h_r) = 100 / 7 = 14 K at the body's middle: the rays' sphere gave the same within a few K. Two causes:
  (1) the felt was taken at the eye, 1.6 m up, 1.5 m from a flame centred 0.5 m up when the feet are a metre off: half
  the flux the trunk gets. ISO 7726 and ASHRAE 55 take a standing person's at 1.1 m (the abdomen): now `FELT_AT` 1.1 m
  over the feet, the server's (which the core reads), the client's HUD and run line, the bots'. (2) 20 kW (4 to 5 kg of
  wood an hour) is a small fire, under the 1 to 3 kW/m2 a metre off that a fire people warm themselves at gives; the
  campfire is now 40 kW (`hrr`, about 9 kg an hour, 12 kW of light, 0.95 kW/m2 at 1 m), so fuel lasts half as long (a
  log 15 minutes) and it breathes twice the oxygen and puts twice the heat into the near gas. Its flame stays the 1 m cell: Heskestad's height for 40 kW on a
  0.5 m bed is 0.4 m, no taller. The plume's warm air adds little beside the fire (cold air is drawn in to it), as
  before. No fire-only factor.
- Now, a bare ape, felt at 1.1 m, an hour (felt C / core C): air -16 C: 0.5 m 38.7 / 39.3, 1 m 11.7 / 37.0, 1.6 m
  -3.1 / 35.0 (cools), 4 m -14.3 / 34.3 (cools); air 10 C: 0.5 m 58.5 / heat stroke, hurt after 109 s; 1 m 34.0 / 38.1,
  1.6 m 21.1 / 37.0 (never harmed), 4 m 11.5 / 37.0. A burning log (`fire::HRR`, unchanged), air 10 C, ten minutes:
  1 m 148 C and 2 m 63 C felt, both deadly; 4 m 23 C and 8 m 10 C, harmless.

### The look-at panel: one word a value, live readings only, coloured by kind [0501, 2026-12-18]
The developer: the panel under the compass was cluttered (a berry bush told its drops, how it is cut and its item's tip).
Decision: the panel shows the name and only live readings, each one word and its value (`Shaft +3000 W`, `Wire -180 W`,
`Flow 2100/1800 W`, `Steam 12 bar`, `Water 60%`, `Heat 422 °C`, `Needs 26 boiler casing`, `Blocked 1`, `Stage 2/4`,
`Grows best in spring or autumn`), each kind its own colour (`hud::note_colour`). A block's heat only from 50 °C or at
freezing; no hardness, tool, metal, light or item tip (the item's tooltip carries them); a plant or a pick-up is its name
alone. The boiler's window keeps its long wording.
Amended 2026-12-26 (the developer: "still a lot of text and clutter"): a fluid's heat by the same rule as a block's, a crop's best seasons
only out of them, no depth of snow and no voltage of a pole line; a steel boiler says what to do (`Needs a safety valve: bursts at 20 bar`,
`Needs a boiler intake`, `Needs more water`, `Heating up`) in place of `Limit fire` and its like, and nothing at full power.

## The journal

- The event list (journal step 1) [0149]: `engine::events::Event`, a typed enum; `ToClient::Events(Vec<Event>)` is
  variant 22 (after `Marks`), sent once a tick before that tick's `Edits`, cut into parts of at most `EDITS_PART`
  (100,000). Kinds in wire order, pinned in `events::tests`: 0 `Edit { at, was, now, by: Option<player> }`, 1 `Fall
  { from, to, block }`, 2 `Worn { item, by }`, 3 `Taken { at, row, by }`, 4 `Craft { recipe, n, by }`, 5 `Fire { at,
  on }`, 6 `Died { by }`, 7 `Laid { at, by }`. A new kind is added at the end; a shipped field never changes.
- Raised in the tick's order by the systems that decide: `Edit` by `edit` (every changed cell, drops and rubble
  included), `/place`, `/structure`, the unheld torch, the torch water put out, a plant cut; `Fall` per move of
  `Falls::step`; `Worn` by `edit` and `prospect`; `Taken` by `take`; `Craft` by `craft`; `Fire` by `furnaces` beside
  `Fires`; `Died` where a death is announced; `Laid` at the Respawn arm. Every changed cell sent in `Edits` has an
  `Edit` or `Fall` before it; a joiner's whole list and a save's load edits have none [0149].
- Who gets them: every `Edit` and `Fall` goes to every client; the others go to clients within `PERCEIVE` (80 m, the
  animals' `SEE`) and the player itself (an event that happened to a player counts as where that player is) [0149].
- Client: `fx::Pending` holds events until their edits arrive; an event pairs with the edit that makes its cell what it
  says (a falling stack moves lowest first); `fx::server_edits`. An `Edit` plays its break or place (32 effects a frame,
  the first three per message tried for a sound); a `Fall` glides in with grains and the slump's hiss; other cells change
  silently; `Worn` for this player plays the tool's snap and chips; the own dig and place are still played at the click
  (`Predictor`). The pair heuristic is gone [0149].
- Not in the recording or the state hash (a pure result of the tick) [0149]. Not moved onto the list: predicted effects,
  the prospecting knock, animal voices, `Fires`, hurt from `Vitals`, thunder, UI sounds [0149].
- Journal data (step 2) [0150]: `data/journal.toml`, built into the binary (`engine::journal::JOURNAL`), a row an entry:
  `name`, `age`, `title`, `question`, `text`, `noticed_by`, `known_by`, `points_at`. Checked at load, failures naming the
  entry: names unique; `age` one of progression's ages (steam, lv, mv, hv, ev, iv, exotic); title, question and text
  present; every `points_at` another entry; every trigger of a built kind naming what exists:
  `look:block:<block>` and `have:<item>` (names as `data/items.toml` writes them, `_` refused). `do:`, `see:`, `need:`
  are refused ("comes with the process runner (step 4)"). Six draft entries (flint, hand axe, plant fibre, clay,
  copper, crucible).
- `journal::State`: unknown 0, noticed 1, known 2 (on wire and disk, pinned) [0150]; every ape now holds every entry
  known, with no triggers (0302, below).
- `ToClient::Journal(Vec<(String, State)>)`, variant 23, pinned `[23, 1, 5, "flint", 2]`, by name not index, owner
  only; sent once when the name is known (0302) [0150].
- Save version 19 added each player's `journal: Vec<(String, State)>`; it is now read and ignored, written empty for a
  player who has joined since (an absent player's old list is carried along untouched) [0150, 0302].
- `/journal` lists the entries by name [0150, 0302]. `data/journal.toml` is not live: read once [0150].
  Instincts are unbuilt [0150].
- The book (step 3) [0151]: key J opens and closes (Keys row "Journal", rebindable); Esc closes; `Menu::Book`, pointer
  freed, nothing paused, not over the title or the death screen. Left the list (`book::Book::rows`): every entry under a
  heading per age by title, in file order; long rows cut with "..". Right the page (`Book::page`): title, text, and
  "LEADS TO" lines for every entry it points at (click to choose); braces in text (`{temperature}`) not filled until
  step 4. Text wraps by the book's `wrap`; list and page scroll by the wheel with a thin bar, scroll clamped in
  `Book::scrolls`. Text at the HUD's size (2 px a font px), page title 3 px; list row 28 px, page line 22 px, title room
  40 px. `book::layout`: a window at most 1100 x 680 UI pixels, 24 px from the edges, list 42 % of the inner width.
  Scripts: `journal`, `entry:<name>`. A menu opening lets go a held pick-up or drink (`play::let_go` via `set_menu`).
  No wire or save change; the visual pass comes later. (The list and page as amended: 0302, below.)

### A meteorite is seen from afar [0304, 2026-11-30]
- A `Meteor` and an `Impact` event go to every client within `events::ERUPT_SEEN` (6 km) of the strike, as an `Erupt`
  does, not within `PERCEIVE`: a fireball and its flash are seen from kilometres off, and F10's big meteorite stands its
  watcher 300 m from the strike (bugs/2026-11-29_15-27-54: "I cannot even see it arrive on the moon"). The impact's
  boom is heard within `ERUPT_HEARD` (3 km), as an eruption's rumble.
- Amends: 0149's "Who gets them" (the others within `PERCEIVE`) for these two kinds.

### Every journal entry readable from the start [0302, 2026-11-30]
- The developer's call: the journal keeps its event list (0149, unchanged) but drops "unknown until done".
- Every ape holds every entry known (`Journal::fresh`); the server runs no triggers (`Server::learn` and its
  `look:` every 10 ticks are gone), keeps no journal in the save (written empty; an older save's states are read and
  ignored) or the state hash, and tells each named ape every entry known once (`ToClient::Journal`, variant and bytes
  unchanged). `/journal` lists the entries by name; setting a state is gone.
- `noticed_by`, `known_by` and `points_at` are still read and checked so the data and saves load; neither trigger
  is needed any more and they gate nothing; `points_at` is the page's "LEADS TO".
- The book lists every entry by title under its age and shows every page with every lead, whatever the server
  says; no open questions, no change marks, no chat notices.
- Nothing else read the journal's state (the recipe viewer and the guides already show everything).
- Replaces: 0150's three states, triggers, notices, `/journal` setting and the journal in the save and state hash;
  0151's open questions, noticed pages and marks; 0027's "a journal fills in from what happens"; 0047's "each ape has
  its own journal" in effect (every ape's is the same, all known).
- Recordings made since 0150 in which a survival ape held anything hashed its journal at every check, so they no longer
  replay (they part at their first check); recordings are throwaway and none is kept for this.

### The journal's book is a quest book [0403, 2026-12-08]
- The developer's call: the journal as a modpack's quest book: clean, colour coded, tied to the recipe window and
  the guides, the things' own textures and models on its nodes.
- Data: `data/journal.toml` gains `[[group]]` rows (`name`, `title`, `colour = [r, g, b]`; wood, fire, metal, food,
  power) and three optional fields a row, checked at load: `group`; `at = [column, row]`, its cell on its age's map
  (one entry a cell; left out, shelved in rows of `journal::SHELF` = 10 under the placed ones, as the recipes'
  pages are); `icon`, a block or item (left out, the first thing `known_by` has). No wire or save change.
- The book (`book.rs`): a tab an age, then RECIPES. The map: 64 px cells, a node a 44 px frame of its group's colour
  with the entry's item drawn by the inventory's `look_of`; a 2 px line from an entry to each it `points_at` (out of
  its side, turning in the gap beside the other's column; straight along a column), the chosen entry's lines lit;
  the groups' legend under it; dragged, or wheeled a cell, only where it runs over its field.
- The page: icon, title, group; text; `known_by`'s things under "MAKE OR FIND" and `noticed_by`'s under "LOOK FOR"
  as slots (click: the recipe window on its recipes, right click: its uses; Esc there comes back to the book);
  "PONDER: <title>" for each guide of one of them (it closes back to the book); "LEADS TO" and "COMES FROM" as
  nodes that go there. The hint names what a click on the thing under the pointer does.
- The journal's key over an item in the inventory or the recipe window opens the book on the entry about it
  (`book::entry_of`: an entry of the file showing it or naming it in `known_by`, else in `noticed_by`, else its
  recipe's page); the item's tooltip says so.
- Nothing is locked, hidden or ticked: 0302 holds. The drafts' leads were changed so no line crosses a node.
- Amends: 0151's list by title and its "LEADS TO" lines; 0150's row (three more fields, the groups).
- Ticks for what an ape has done: 0405.

### The journal ticks what an ape has done [0405, 2026-12-09]
- The developer's call ("Add ticks", asked whether the quest book should mark the entries an ape has done).
- An entry is done once a survival ape has held one of its `known_by` things (the page's "MAKE OR FIND"; a
  recipe's page: the item made). Any one of them is enough. A creative ape's slots tick nothing; what it still
  holds when it goes back to survival counts, as a `/give` does (the review's finding, accepted: the server
  does not know where a held thing came from).
- The server decides, when an ape's slots change (`Journal::had` beside the inventory message in `tick.rs`): no
  work on a tick without a change. An ape's journal is a state an entry again, `Known` for done; a new ape has none.
- Kept by name in the ape's save, in the journal field save 19 already has (no new save version; an entry renamed
  loses its tick until the thing is held again; a save from before 0302 keeps its known entries as done, its
  noticed ones not). Told to the ape's own client each once (`ToClient::Journal`, variant and bytes unchanged;
  nothing sent while nothing is done). Not in the state hash, a present ape's or an absent one's, so recordings
  replay as before; the one exception (the review): a recording made from a save of before 0302 in which an ape
  that never came back had journal states hashed them and parts now. Recordings are throwaway (0302).
- The book: a green tick on a done entry's node (map, page head, leads), "DONE" beside its group on its page, and
  a count on its age's tab ("THE STEAM AGE  5/25").
- Nothing is hidden, locked or gated by a tick: 0302's "every entry readable from the start" holds.
- Replaces: 0302's "every ape holds every entry known", "keeps no journal in the save" and "tells each named ape
  every entry known once"; 0403's "nothing is ticked".
- A server from before this names every entry known: a new client shows every entry ticked there until the
  server is updated.
- Not done: a tick by looking (`look:` in `known_by`; no row has one), a notice or sound when an entry is done,
  rewards.

### Friends share the journal (ADR 0745, 2026-12-26)
- Claude's pick (the coordinator's go-ahead), not judged by the developer yet; amends 0405.
- What one of a world's players has done is ticked for all of them, here, away or new: the next goal follows the base, not
  who held the item. It opens the small upgrades for everybody too; an upgrade is still paid for and owned by each.
- Each their own stays what hangs on what one carries: the rare finds (0729) go by a player's own journal, for they need the
  pick, and a page one tracks stays tracked until one holds its thing.
- `Server::pages` is everybody's journals put together (`share_pages`), and what a client is told. It is worked out, never
  saved: a save keeps each player's own as before, so going back to a journal each is telling `Client::journal` again and
  asking it in `boost`.
- `/start` moves the journal of the whole world on, as its camp stands there for all; one of an earlier age opens again only
  what no other player has done.
- Not taken: only friends nearby (who was away would be asked for machines the base has), and a journal each (the same).

### The journal's book is drawn half as large again [0406, 2026-12-09]
- The developer's call, on seeing the quest book: "Make a bit bigger and the texts even more clear".
- On a UI of 1920 x 1080 or more the book is laid out for a UI 1.5 times smaller and drawn that much larger
  (`book::zoom`, `ZOOM`; the pointer is brought into the layout by `App::book_point`): its window takes most of
  the screen, a node's item is 48 px and the body text 3 screen pixels a font pixel (whole pixels, so the
  strokes stay even). A smaller UI keeps the plain size (text 2), down to the smallest window.
- The quiet texts (tabs not shown, the legend, the hint) are brighter and opaque, the page's labels full cyan,
  the body text nearer white.
- The UI scale setting still scales the whole HUD, the book with it.
- Corrected the same day: the rule went by the UI's size alone, so on the developer's own 2560 x 1440 window (scale
  1.5 by default, a UI of 1707 x 960) the book was no larger at all (seen in a frame filmed with those settings).
  `zoom` now takes the interface scale: the most, up to 1.5, that leaves the layout no smaller than a 1280 x 720
  UI's and the text on whole screen pixels (1.5 at scale 1 and 2, 4/3 at scale 1.5: 4 screen pixels a font pixel).
- Not done: a setting for the book's size alone.

### The strip under the journal's map names what to do next [0407, 2026-12-09]
- The developer's call: "I really dont think we need a legend for things like wood etc... maybe use that for
  actual useful info".
- The groups' legend is gone (a page still names its entry's group in its colour). In its strip: "NEXT" and the
  titles of the tab's entries to do next, in the journal's order, as many as fit: not done, and every entry of
  the tab that leads to them (`points_at`) done (`Book::next`). At first those are the entries nothing leads to.
  "ALL DONE" when every entry of the tab is; no titles on a tab without leads (the recipes).
- Replaces: 0403's "the groups' legend under it".
- Not done: a click on a title to go to its entry; a check at load for a loop in `points_at` (two entries leading
  to each other would never be next; the review's note, no row does).

### The journal's main path is gold, the rest optional [0408, 2026-12-09]
- The developer's call: "have our main path in the book have a golden border and the grey ones are basically
  optional, like the crusher".
- Data: a row's `main = true` puts its entry on its age's main path (left out: optional). The Steam Age's, Claude's
  pick, to be corrected by the developer: flint, plant fibre, workbench, flint tools, campfire, fire making,
  charcoal, clay, crucible, clay mould, copper, copper tools, bloomery, iron tools, lead, dynamo, circuit.
  Optional: planks, chest, bucket, tin, bronze, food, wild crops, farming, and a new entry for the crusher (planks
  lead to it: its recipe is planks, a copper ingot and stone). A test holds the path together: a main entry that anything leads to is led to by a main one.
- The book: a main entry's frame is gold, an optional one's grey (a recipe's page too); a line between two main
  entries is gold, any other grey; the group's colour stays as the tint inside the node and the group's name on
  the page. The tooltip of an optional entry says "(optional)"; the NEXT strip names the main path's entries first.
- Replaces: 0403's "a frame of its group's colour" and its lines in the group's colour.
- Not done: the word on the page itself; gating anything on the main path.

### The journal names one goal, on the HUD and in the book [0410, 2026-12-09]
- The developer's call: "set this up as great as you can": goals always reachable and clear, an overview of
  what the game has to offer, tied into the game, spacing and colours that keep engagement; "the foundation of
  our way to show progress". What other games and the studies say: `docs/research/journal-ui.md`.
- **The goal** (`Book::goal`): the main path's first entry to do next (not done, everything that leads to it
  done); or the entry the ape tracks with its page's button, until that is done. None once the main path is done.
- **On the HUD:** a card in the top right corner for a survival ape (only it is ticked): the goal's node, "GOAL"
  ("TRACKED"), its title, "Get: <the things that tick it>", the journal's key, the main path's progress along
  its foot. When an entry is done in play the card turns green for 5 s with a sound: "DONE", that entry, "Next:
  <the goal>". The setting "Goal on the HUD" hides it. On a UI too narrow for the compass and the card side by
  side it stands under the compass's rows.
- **In the book:** J opens it on the goal (unless a page still to do was left open). The map tells three states
  apart: done (ticked), to do next (a soft ring that breathes, the goal's wider), for later (under a veil; still
  opened by a click, nothing is locked). A bar under each tab's words; "MAIN PATH n/m" with a bar in the title.
  The strip names the goal in gold before "NEXT". A page starts with its goal ("GOAL: GET THIS", or "ONE OF
  THESE": holding any one ticks it) and the button that tracks it, then its text.
- Client only: nothing new on the wire or in a save. The tracked entry is not saved (a restart goes back to the
  main path's next). A save's ticks at the join are told from an entry done in play by the ape standing in the
  world and the message's size, so a join's few ticks can show once as just done.
- Replaces: 0403's page order (the text first, "MAKE OR FIND" after it); 0407's strip naming only "NEXT".
- Not done (the research's list): counted steps, a mark in the world, milestones.
- The review found the card, placed in the corner itself, over the ground's name, a first-hour hint and the
  looked-at panel: it stands at the right edge under those rows (124 down) at every width.
- The card says what the goal takes (the developer, the same day: "free rein to make it as good as you can"): under
  "Make: <thing>" each thing of its recipe (grid, or a furnace's work with its mould) with how many are held of
  how many, green and "Ready" once all are; "Find: <thing>" for a thing with no recipe.

### The journal covers everything made, in three ages [0411, 2026-12-09]
- The developer's call: "an overview of what the game has to offer"; free rein on how. The journal had 26
  entries for 168 made things.
- **The ages** are progression.md's three: `age` is `steam`, `electric` or `space` (was a list of seven from
  before 2026-11-30, of which only `steam` was used). A tab an age, then the recipes; the tabs' words shorten
  when they do not fit ("STEAM  5/51", then "STEAM").
- **36 new entries**, drafted from the data and the docs alone (recipes, items, blocks, shafts, power,
  playing.md), a family of things an entry (holding any one ticks it): the Steam Age has 51 (torches, clothes,
  leather, packs, armour, furniture, glass, bronze and steel tools, shafts, the shaft machines, the boilers, the
  blast furnace, steam gear, rails), the Electric age 3 (cable, lamp, flywheel), the Space age 8 (the suit, the
  electrolyser and tanks, silicon, the solar panel, propellant and Luna's minerals: they are made from what Luna
  holds). Three groups more: gear, machines, space. Their words are drafts, as the file's first 26.
- **The main path** (replaces 0408's pick; Claude's, to be corrected by the developer), 39 entries: flint, plant
  fibre, workbench, flint tools, campfire, fire making, clay, copper, crucible, clay mould, copper tools, planks,
  charcoal, bucket, tin, bronze, bloomery, iron tools, glass, portable boiler, shafts, trip hammer, pipes and
  gauges, wire drawer, leather, bellows, blast furnace, steel boiler, dynamo, vacuum pump, lead, circuit; copper
  cable, electric lamp; space suit, electrolyser, silicon, solar panel, rocket propellant.
- **The file's order is the order the goal walks** (ADR 0410): the first main entry that can be done next, so a
  main entry stands after the entries whose things its recipe takes. The review found the wire drawer (iron
  plates, from a trip hammer on a turning shaft) before anything that turns one: the portable boiler now comes
  before the shafts, and the bucket, the pipes and gauges and leather joined the path because the boiler, the
  bellows and the pumps take them.
- **A lead is what must be had first** (an ingredient, a station, a tool, power), the review's rule: six leads that
  were only themes were changed (the shafts hang on the boiler and the planks they are sawn from, rails on the
  bloomery, the steam gear on steel).
- **The maps:** the Steam Age's is 10 columns by 12 rows, as wide as the field at 1280 x 720 and scrolled down
  by the wheel; a test holds that no line crosses a node.
- The review also corrected four sentences against the recipes (the bed, the fibre clothes' bench, the water
  wheel, the rails' speed, helium-3's yield). Not checked against code by anyone: the chutes' and conveyor's
  pace, the digger's bore, the boiler's time to steam.
- Not done: entries for things found and not made (ores, rocks, creatures); the rocket (not in the game);
  pictures for the things that have none (the tanks, silicon: they show as plain blocks).

### An age's end shows in the middle of the screen [0493, 2026-12-18]
A journal entry may name the age it ends and the next (`ends`, `begins`: the ages' names as shown). Done in play, it shows a
pop-up over the crosshair for 6 s, its last second fading: "The <ends> is over" large in gold, "The <begins> begins" under it. The
circuit ends the Steam Age (its entry now ticked by the circuit only, no longer by a vacuum tube), the Compute Box the Electric Age.
Once per ape and world, as the ticks are: the server's first journal message since the join (the save's ticks) is sent even empty,
and the client takes it as no news (`Book::news`); that also ends the goal card's old guess by the message's size.
Alternatives rejected: an item row naming the age it ends (the journal already keeps what each ape has done, saved);
a new message (the empty first word tells the same with no change on the wire).

### Small upgrades for the ape's own body (ADR 0733, 2026-12-26)
The developer chose "a small win every 20 to 30 minutes" (2026-12-26); which upgrades, and their prices, are a proposal. Nine
kinds, 37 steps (`data/boosts.toml`, `engine::boosts`): dig, walk, reach, pick-up, landing, hunger, breath, healing and how long
tools last. A step opens with a main entry of the journal and is made once in the journal's Upgrades tab from up to four kinds of thing in the pack,
a few minutes' worth (`cargo run -p engine --example pace -- upgrades`); no item, no slot, no recipe. It is the player's for good, a death included, kept by name
(save part `boosts`). A line under the goal card names one only while it can be made from the pack; the journal's key then opens the book on this tab, once a step. The drone worked through has none of them; `/start` gives those of the way there but the last three.
- The server keeps and applies them; the client is told its own (`ToClient::Boosts`) and steps, digs and aims by the same numbers (`Input::haste` is set on both sides, as `jet` is).
- What a player threw down itself comes back only from 1.5 m, however wide its pick-up (until the world is loaded again, which forgets whose it was).
- Paid with whole things only (no oxygen tank breathed from), and a press names the step it buys, so a double click buys one.
Rejected: a bigger pack (the worn packs are that) and an earlier grapple gun (it comes soon after steel as it is).
Open: how the numbers feel in play.

## Guides

### Guides: how-to dioramas from data, drawn on the CPU [0239, 2026-11-26]
A guide is a file of `data/guides/` (engine `guides.rs`, schema checked, a test reads every one): a title, the
blocks and items it is `of`, a `size` of up to 16 cells an axis over an optional `floor`, and `[[step]]`s of a text
line each that `place` cells or boxes, `remove` cells, `callout` a cell, `highlight` cells, put a cell's model in a
`state`, and `wait`. A step's changes come one every 0.12 s, each falling 0.3 s into place, then the text's reading
time (1.5 s + a character / 18, at most 8). `{act}` in a text is the key bound to that action now.
The guide key (G, a binding) held 0.5 s over an item in the inventory or viewer (its tooltip says so) or the block
looked at opens that thing's guide as a menu page; `/guide [name]` lists or opens one; the first guides are the
crucible and the basic controls, with a multiblock template under `data/guides/templates/` (not loaded).
How it is drawn, and the screen round it: the next entry (0453). A model's state shows as rising embers and a warm flicker, not
its effects, sound or light.
Open: opening a guide from a crucible's window closes the window (it is the inventory menu's exit).

### The ponder screen: a list, sharp scenes, what goes in and what comes out [0453, 2026-12-12]
The developer (2026-12-11): make ponder cleaner, prettier and better laid out; the pictures were not clear; improve the showcases.
- One screen: the guides in a list at the left under their groups (the one open lit), the scene, a bar a step long, the step's text
  and Back, Pause, Next, Replay. `/guide` alone, or the guide key over nothing, opens the list.
- The picture has the window's own pixels (`guide::Pic`), drawn on a worker in four bands (`Stage`), uploaded as a texture and laid
  between the UI's rects; the frame thread only swaps a finished one in. It is framed on what the step shows.
- A callout may show `from` and `to`, items with counts (`["3 malachite rubble"]`): what goes in, an arrow, what comes out.
- A text says `{place}` for the place button, never "right click". Water in a scene lies in the ground, not on it.
Alternatives rejected: the scene in the GPU's own pass (its lights, bounce light and targets for a few hundred cells).
Cost: about 0.5 ms of the frame thread while a guide is open at 2560 x 1440 (docs/perf-debt.md, 0239's row).

## Chat, commands and the debug UI

- Font: the game's own `data/font.txt`: squared capitals 5 x 7, round ones with the top-left corner cut; ADR 0030
  gives it real small letters (8 rows for a letter with a tail). `hud::font_cells` reads it into 8 x 8 cells,
  `hud::font_wgsl` puts them into `overlay.wgsl` as `FONT`; glyphs 32 to 126 of a `Rect` are ASCII; text two pixels a
  font pixel with a shadow (`Paint::text_flat` without). A test checks every printable character is drawn [0023, 0030].
  Open taste call: the squared N and M beside real small letters [0030].
- Menus' look: a shade down the left that fades, the page title large in capitals by a cyan bar with a readout under it,
  a numbered list ("01 Singleplayer"), the button under the pointer a solid cyan box in corner brackets with dark text;
  the bug form a dark panel with cyan corner brackets; the title page shows the logo (`hud::logo`: TECHNOAPE at 12 px a
  dot, white over cyan in the lower three rows with a navy shadow, the O a ringed planet) [0023].
- Chat: `ToServer::Chat(String)` / `ToClient::Chat(String)`. The server passes a line as `<name> text`, says when a
  player joins or leaves, runs a line starting with `/` as a command answering its sender alone; lines cut to 256
  characters, control characters dropped. The client shows the last ten lines for ten seconds, more while typing. T
  opens the bar, `/` opens it with a `/`, Enter sends, Esc closes; keys and mouse go to it. Up and down bring back sent
  lines. Commands run on the server (the same for bots, in the recorder and replay) [0023].
- Commands: `/time [set <hh:mm|sunrise|day|noon|sunset|night|midnight|seconds> | add <seconds>]` (names go forward to
  the next such hour at the spawn, `sky::next_hour`; seconds set the world time), `/playmode [creative|survival]`,
  `/give <block> [count]` (64 by default), `/goto` (Terra and Luna by name, `home` or `spawn` for Terra's spawn; the sun
  in creative only, five sun radii from its centre; `planet` and `moon` are gone [0036]), `/help`, `/timewarp n` (1 to
  10000, up, down; `.` and `,` step it: the server's clock ticks n times faster, `You` carries the warp, the client
  eases its sky clock; only the clock speeds up, not the physics), `/place <block> [face i j layer]` (the block under the
  feet or the one F3's "Feet in" names; replaces what is there, never a cell a player stands in; negative face refused;
  free) [0036], `/heal`, `/feed`, `/hurt`, `/journal`. shortcut: every player may run every command until
  an operator role exists [0023, 0036, 0145, 0150].
- Tab completes a command: `engine::net::complete` lists the words that can stand at the cursor (commands, options,
  block names); once the list shows, arrows pick from it. A server test runs every line the list can build [0023].
- The soak sends a chat line or a command now and then, so they run under the replay check [0023].
- Esc menu (play): the game darkens under "Menu" (it does not pause): Back to game, Settings, Waypoints, Main menu, Quit game; the pointer is free
  and the world runs on. Left click goes to the next value, right click to the one before; each change applies at once
  and is written to `settings.txt` (`settings=` names another). Only play reads it. A new size remakes the surface, depth,
  capture buffer and bounce light's targets (`App::resize`) [0023, 0028]. Arrows change values on the settings pages
  only; elsewhere Enter presses [0023].
- Title menu: a start without arguments opens "TechnoApe" over a throwaway world (`title=1 save=0 record=0`) seen from
  orbit: its rows and view as in "The start is one picture ..." [draft] below. The HUD and chat are hidden under it. Singleplayer
  lists the newest six saves under `saves/` by name, New world (the first free `saves/world-N.sav`, seed from the clock)
  and Back. Picking one closes this world and starts the game again as `run=play onscreen=1 save=<file>`; Main menu
  from the pause menu goes back the same way: a fresh process per world; the old window stays until the new one has
  drawn (ADR 0038 A) [0023]. Open: one process, one window, a loading screen (the developer's "separate task next")
  [0041].
- The start is one picture from the double click to the title, the title goes on with the last world, and the game has an icon
  [draft, 2026-12-26; the developer asked for a better start and menu and an icon, the looks are Claude's]: every loading screen is
  `hud::loading` over `hud::night` (stars, a planet's edge), at the interface's scale: what is done, a bar the logo's planet rides, a line on the
  game every 7 s, and at the foot what the game is built with. DLSS's name so stands from the first picture on, and the splash is only
  what is left of its 2.5 s (`boot::shown`). The title's rows and the world list's are cards (`hud::card_boxes`, a label's part
  after `:` the line under it): Continue (the newest save that can still be played; not there without one), Singleplayer, Multiplayer
  with the server's state, Settings, Credits, Quit game; the list has New universe first. The planet stands right of the menu
  (`menu::title_pose`, field of view 40 whatever the setting). The icon is the logo's planet with its ring
  (the developer's call, over an ape; the moon on it went at their word, in the name too), painted by `tools/icon.py` into `data/icon/`: in the exe
  by `build.rs`, on the window and the taskbar by `icon.rs`.
- Removing a world: right click or Delete on a world of the Singleplayer list asks first; the row that removes is never
  the one under the pointer that asked. The save moves to `saves/removed/` under the first free name
  (`menu::remove_world`); nothing is deleted. Scripted: `rclick:k`, then `click:` the removing row; `remove` is Delete
  [0023].
- F3: eight titled panels (`hud::Section`, `hud::panels`, `App::debug_sections`): Performance, Simulation, Position,
  World, Player on the left; Drawn, Machine, Session on the right. Labels dim, values white, a value with a limit green,
  amber from three quarters of it, red over it (ADR 0004: the frame's worst 1 % against 8.3 ms, RAM and VRAM). Text
  shrinks (2, 1.5, 1 pixels a dot) before the columns would meet. The bug report's F3 lines are the same rows as `[Group]`
  and `label: value` [0023].
- Simulation panel: a local server's ticks timed in play (`Server::tick_ms` drained into `App::ticks`, ten seconds):
  typical and worst tick against the 50 ms a tick has, ticks a second of 20, a bar per tick with a line at half a tick
  (green under, amber over, red over a whole tick). A remote server's times stay there [0023].
- The looked-at label: what the crosshair is on named top middle with a swatch, "gives light" or "metal" under it
  (`hud::looking_at`); hidden under F3, menus and the title [0023].
- The aimed block's outline turns slowly through the colours (hues along its edges) and is three pixels wide (the ghost
  drawn nine times a pixel apart, `overlay.wgsl`); held dig stays red, held place green. Default now an RGB wave,
  saturated, a turn every 3 s (taste default) [0023, 0041].
- F9 bug report: the next frame is copied (without the form), then the form takes the text. Enter writes `bugs/<UTC
  time>/` on a thread: `report.md` (text, a `run=stand` line for the same view, F3 lines, inventory, the last 50 chat
  lines, the arguments), `screen.png` at full size, `world.sav` (a copy of the save when there is one, up to 30 s old;
  what the report is about says whether, below).
  The commit comes from build.rs (`+changes` when tracked files differ). `bugs/` is not in git [0023].
- Scripted inputs (`acts=`): `t`, `/`, `type:text`, `back`, `enter`, `cancel`, `say:text`, `f3`, `f9`, `space`, `fly`,
  `up`, `down`, `earlier`, `later`, `tab`, `C`/`c`, `warp+`/`warp-`, `esc`, `click:k`, `rclick:k`, `point:x:y`, `remove`.
  Bots have `say <text>` and print what they receive as `{"bot":..,"chat":..}` [0023].
- shortcuts: no cursor movement inside a line, ASCII only; the title lists six saves, no scrolling or renaming; the
  menu's text keeps its pixel size at every resolution (the interface scale in ADR 0028 covers the HUD); no setting yet
  to hide the looked-at label or pick the outline's look (the Interface page of `docs/design/settings.md`) [0023].

### The open chat scrolls and goes to places; one command list; creative's held hands [0218, 2026-11-25]
The developer's calls (F9 reports of 2026-11-25 evening). While the chat is open the pointer is free and the wheel
scrolls back through every kept line (3 rows a notch, 20 rows shown). A chat line with a place written `x,y,z` (three
numbers, no spaces: the volcanoes' lines, /erupt's answer; `engine::net::place_in`) is marked green and underlined
while the chat is open; a click on it sends `/goto x,y,z`, which in creative stands the player on Terra's ground over
that direction (survival is refused, as `/goto sun`). /help's lines are `engine::net::HELP`, and the command line's
completions take their commands from it, so the two never differ (/spawn added to /help). Creative's bare hands dig or
place one block at the press and again every 0.25 s while held, with no held (green or red) ghost; the build hammer
keeps its drag. /time and the top bar say the season where you stand on Terra. Making a universe or fetching a
server's map is a plain loading screen (the logo, what, the stage, a bar), no menu's buttons.
- Alternatives rejected: a click on the place's own characters only (a row is wide and a place is short; the line is
  the target); repeat in survival (its dig keeps its dig time).

### One report form for everything, and a list of them [0582, 2026-12-23]
The developer: "lets combine bug report/gameplay feel/ etc.. all the same UI where u choose what this report is
about". F9's form (0023) has a row of what the report is about, `report::ABOUT`: Bug (chosen as it opens), Gameplay,
Looks, Sound, Balance, Lag, Idea; Tab, Shift+Tab or a click chooses, the pointer is free while the form is open, and
each asks its own question. The folder and `report.md` are 0023's, titled `# <about> report <UTC time>`; the save is
copied for Bug, Looks and Lag only. Each report adds a line to `bugs/reports.md` (folder, about, body, words), so a
playtest's reports are read in one place. The view line names the body stood on (it was Terra only);
out in space there is none.

## Settings pages and key bindings

- Every setting is a row of data (`settings::DEFS` in `crates/client/src/settings.rs`): key, label, kind (choice,
  slider, stepped number), default; values are `f64`, a choice its index. A new setting is one line in `settings!` and
  one entry in a page's list; a row can stand on two pages. A setting gets a row only when what it changes exists
  [0028].
- Built pages: Display (resolution, monitor, mode, max FPS, background max FPS, VSync, field of
  view, brightness), Graphics (preset, detail, sun shadows, bounce light, reflections, lamp light, block textures,
  stars), Controls (sensitivity, zoomed sensitivity, invert look, zoom held or pressed once, the double tap's time), Keys,
  Accessibility (interface scale, high contrast, and rows shared with other pages). Window resolution
  choices are those that fit the screen; display modes: windowed, windowed fullscreen (borderless at the screen's size),
  fullscreen (exclusive at the chosen size). Field of view 60-110, sensitivity 0.25-3x, detail distance (`Opts::k`
  3-8) [0023, 0028].
- Key bindings: `settings::ACTS` lists every action with two bindings (a key by its place on the board or a mouse
  button) and the input (`App::act`) its press and release make. `Settings::held` asks if an action's binding is down.
  Esc, the wheel and keys inside a text field are fixed. A clash is allowed and named on both rows [0028].
- The file stays `key=value` with a `version=` line; a bad value keeps the row's default; an unknown line is written back
  as it was. `dump=1` prints what a file means as one JSON line [0028].
- Defaults draw today's picture; only play reads the file; every graphics switch is off at its default (`Globals.opt`
  0, brightness 1, bounce on). Default field of view 70 (the gate's views moved by half their pixels at 80). High is the
  default preset [0028].
- The frame cap sleeps until the next frame is due (`App::cap_hz`, in `about_to_wait`), on screen in play only: the
  refresh rate, half of it, a number, or none; 30 when the window is not in front. VSync is its own
  row, off by default. Off-screen play has no display and no cap [0028].
- A display change that can lose the picture (resolution, monitor, mode) opens "Keep these display settings?" and goes
  back after 10 s; off screen there is no question; `confirm=1` asks anyway [0028].
- The menu shows as many rows as fit and scrolls (wheel or arrows); arrows and Enter do what the pointer does. The
  interface scale draws the whole HUD in its own pixels [0028].
- Shader switches: bits in `Globals.opt.x` (sharp sun shadows, no reflections, flat block colours, no stars);
  `Post.cfg.w` and `Post.tune` (bounce off with a flat fill from the sky; brightness as a curve over the finished
  picture) [0028].
- Scripted (`acts=`): `next`, `prev`, `go`, `nudge+`, `nudge-`, `scroll:n`, `bind:name`, `key+:name`, `key-:name`,
  `click:k` (a row of the whole page) [0028].
- The Keys page: `Settings::key_rows(query)`: a search row, then each group's heading and actions, then the defaults; a
  query keeps an action with a word that starts with it or a key named by it. A fixed-width table; `hud::menu` takes a
  tone per row: red for a shared key, plain text for a heading [0036].
- The search is the first row of every settings page and finds on all of them (`Settings::rows`, 2026-12-26): settings by name or option, keys by
  action or key, by the help's words only where those find none.
- Waypoint marks hidden by the action `waypoint_overlay`, default K (setting `waypoints_shown`, on, a row of the waypoint menu since the developer's call of 2026-12-26; an older
  file that had it off gets it on once, 2026-12-23) [0036].
- Wheel: a cylinder's or cone's height while the hammer holds one, else the flight speed while flying, else the hotbar,
  round its ends [0036].
- shortcuts: no render scale (the composite reads the G-buffer pixel for pixel); the frame cap, VSync,
  monitor row and exclusive fullscreen are on-screen only and not scripted; the bounce light's "off" fill is one flat
  colour from the sky; the presets hold five rows. Not built with their systems: crouch, auto-step, the space mouse's
  other mode, sound rows, interface rows beyond the scale, the world's and server's pages (`docs/design/settings.md`)
  [0028]. (Sprint was in the "not built" list and was built by ADR 0118.)

## Navigation and the HUD's look

- A place is a body, a latitude, a longitude and a height. North is the body's spin axis; Terra's longitude 0 runs
  through the spawn, a moon's through the middle of the face turned to its planet (`crates/client/src/nav.rs`) [0030].
- A compass strip and waypoints: earned in survival, always there in creative (the tool that earns them does not exist
  yet). Made and changed on the map alone (ADR 0476 below); kept beside the save as `<save>.waypoints` and go with
  a removed world [0030]. (The pickers and hiding one: ADR 0458 below.)
- A waypoint has a colour, an icon (diamond, square, plus, ring) and a view: on its own body (default), always, or within
  a radius (0.5 to 100 km). File line `body|x|y|z|colour|icon|view|name`; old `body|x|y|z|name` lines still read.
  Waypoints on another body are drawn where that body is now (`World::place`). A waypoint set to "always" is drawn
  through the bodies in front of it [0036]. shortcuts: no rename or recolour from other pages, one on another body is
  not shown in the old form, a remote server's waypoints are not kept (need a file per server) [0030].
- Every panel is one dark glass with the accent down its side (`hud::PANEL`): F3, chat, hotbar, labels, menu rows. The
  hotbar shows each block as a little cube, top and sides in the block's colours (flat colours, not textures). The world
  is dimmed under a menu (a blur needs a pass, not done). A menu page's rows come in from the left over 0.14 s and the
  lit row moves out 8 pixels in 0.1 s; click targets do not move; a scripted off-screen run shows no motion (`motion=1`
  does) [0030].
- Open: the globe map waits for the bake and the attitude ball for the jetpack [0030]; the look has
  no settings yet (the Interface page) [0030].

### The top of the screen says only what is new or harms (ADR 0731, 2026-12-26)
The developer: "keep text consize", "still a lot of text and clutter". The compass keeps its winds, ticks and marks; its numbers and the
heading in degrees are gone. The line under it names the world and the season for 6 s when they are new, and the felt temperature only while
it gets to the body (`vitals::COMFORT`, less the clothes' warmth, past a suit's heater and cooler; a degree of play); with nothing to say it
is not drawn, and what stands under it stays where it was. The ground's name goes after 6 s too; a vent's or a flood's warning stays.
Coordinates and height in creative are a setting, "Coordinates in creative", off by default (Claude's pick: the developer had asked for them
always, 2026-11-11). The goal card says where a thing lies or is made in place of naming it twice ("Flint", "Find: flint").
The same day, the same words: the core's sign over the hotbar shows while one is cold or warm, and flashes grey as one is well again (Claude's
pick; the inventory has the number). A pipe says what it holds, its pressure over the air's, and its heat, steam and burst (from `overlay::TIGHT`) only while they
matter; a crop no longer lists the air it grows in, and says when that holds it back. A saved picture's card names the folder, not the file.

### Waypoints: choices drawn, a click away keeps the name [0458, 2026-12-12]

From the developer's reports bugs/2026-12-12_09-16-51, 09-17-04 and 09-17-32.

- **A click away keeps what is typed, in every menu field.** The mouse's press goes to the open menu while a row's field
  is typed into (`menu::takes_press`); only the chat's line and the bug form hold it back. A click on the field itself
  goes on typing. Esc stays the way out that keeps the old text, as in every other field.
- **Colour, Icon and Shown open a picker** (`Menu::Pick`): every choice drawn as a tile (`hud::tile_boxes`), the present
  one in brackets; a click takes one and goes back. The page's rows draw the colour and the icon themselves. Replaces the
  click for the next value and the right click for the one before [0036].
- **20 colours** (`nav::COLOURS`). The file keeps a colour's place in the list, so colours are only ever added at its
  end; a line of the first format, which has none, still takes its by turn through the first six. A test keeps every two,
  and the Death mark's bone white, at least 0.2 apart in RGB. A new waypoint takes the first colour the fewest have.
- **A hidden waypoint** shows nowhere in the world and keeps its view; in the file the view
  has `off ` before it (`off body`). An older build reads such a line as the first format, with the fields in its name.
- Not built: groups, sharing one in chat, more icons, sorting by name, waypoints kept for a remote server.

### Waypoints live on the map; held things and turning bodies; the pipes' style [0476, 2026-12-16]

From the developer's reports bugs/2026-12-16_18-29-08, 18-30-05, 18-30-58-crash, a clip of their play, and their words:
"remove the hotkey to make a waypoint and have it just be a single but good and clear system in the map", "when u double
click on the map it will make one with the new create settings ... if its a existing one u can click edit or delete".

- **One place for waypoints: the map.** Two quick clicks on the globe make a waypoint there and open its settings; a click
  on one shows a green Edit and a red Delete under it; a gold button marks where you stand. A picture of a mouse with its
  left button lit says so at the map's foot. The key N, the `waypoint` act, the pause menu's list, its distances in
  columns and the right click that removed one are gone; the map writes each one's distance beside its name instead.
  Survival still makes one only on charted land (ADR 0077). The map shows a hidden waypoint faint, else nothing could show
  it again.
- **The page's buttons have one order** (`places::sheet` since One map) that their words, boxes, drawing and clicks go by: a button
  added to three of the four made every open of the map a crash.
- **What is in hand keeps its light.** The bounce light's history followed the ground behind a held thing, so old light
  slid over it at every step. The G-buffer's distance gives its last bit to say "in hand" (`gb_pack`, `fs_model`), and
  such a pixel's history is the same pixel's of the frame before. The offhand's thing is treated as the hand's (it was
  shaded by the player's own body, and cut by walls).
- **Bodies turn, not snap.** An animal's drawn heading and a figure's body come round at up to 7 rad/s, eased
  (`watch::turn_to`); a figure's head looks at once, the body follows.
- **Things on the ground** are drawn larger (0.6 m across, tools 0.8, at most 1.5 times): the drawing alone, not the
  server's box.
- **Fluid blocks share the pipes' look**: the pressure tank, lagged pipe, boiler intake and safety valve are painted
  in the pipes' plates with the pipes' own flange where one joins, and a joint is a dark seam between two bright rims, so
  an upright pipe's joints read too.
- **The pump** follows the developer's picture: a copper body in bronze trim with two vents on a dark bed, a grey head
  open in front (no glass, their call) with the wheel turning in it, a dark port where pipes join. One block tall; it no longer
  reaches into the ground. A shaft that joins in front ends in a bronze collar.
- **A shaft is a true octagon** on every machine ("that shaft does not look right": two crossed squares were a star).

Replaces 0458's list and Hide/Show rows, 0030's N, 0077's click and right click, 0402's two-block pump and 0421's steel drum.

Amended by 0533: the list is back as the waypoint menu, opened from the map and the pause menu; the map still makes
one and edits them, and the list adds New waypoint here (at your feet). And by One map (below): Edit and Delete stand on the
waypoint's card, and the map's own list has the waypoints in place of the key to the menu.

### One way to tell the player something (ADR 0664, 2026-12-24)

The developer: "every system to become more clear and concise that helps the player on what to do", since players of this game cannot search for a guide;
"all the text for launch and prospecting gets dropped in the chat cluttered". Every text has one place, listed in
[`../design/telling.md`](../design/telling.md):

- **The chat** is for what players type, answers to commands, who joins or leaves, deaths and sleep. Nothing else writes to it.
- **A card** (`engine::notice::Notice`, bottom left, three at most, 7 to 14 s) tells what just happened or why a press was refused: a title of at most 32
  letters and one line of at most 60 on what to do. A card about the same subject replaces the old one. The opened chat keeps them to read back.
- **The look-at panel** says what a machine that stands still needs next (`factory::Why::needs`), in the words the factory overview counts by.
- **Prospecting** answers on one card: an arrow that turns as you do, and the distance counted down as you walk; the choice of ore is as before (0600).
  The compass keeps the way as long as the card is followed, five minutes at most.
- **A lift-off** speaks on its own panel only; those out of its hearing get one card.
- **The player's own body** (`vitals::Unwell`, `Harm::says`): hunger, cold, heat, bad air, radiation and a suit running empty each get a card before they hurt and
  one as they turn deadly, not again within 30 s, and never a milder one over a deadly one.
- **A tool too weak for a block** says so as the dig begins (`edit::wrong_tool`), before the block is lost for nothing.
- **A fire a hand feeds** (a campfire, a bloomery) names its next step alone, in the order a hand puts it right: the ore, the fuel hot enough by name, the bellows, the light.
- **The goal card** says where the thing is made ("In a bloomery") over the row of what it takes.
- Wire: `ToClient::Notice`, `ToClient::Needs`, six more `Why`s at its end; PROTOCOL 0x7A_0041.
- Alternatives rejected: a new screen of messages (the developer wants one map and few screens); shorter chat lines (they still push away what players say).

### One map for all that is far away (ADR 0608, 2026-12-23)

The developer: "our map will be a screen with lots of usecases so the players doesn't need 10 million interfaces", and yes to "all of them" of the
proposals made from it. The rule: what is far away is on the map, what stands before you is clicked in the world. New overviews and pickers are a
view of the map or a card on it, not a screen of their own.

- **Three parts, always in the same place** (`crates/client/src/places.rs`): the views along the top, the list of worlds and places at the left, and
  at the right the card of the one thing picked. The globe is between them; a click on a mark there and on its row in the list do the same.
- **A view is what you look for**, not a kind of picture: Land, Travel, Ore, Weather, Factory. The six pictures of ADR 0241 are under the view they belong to.
  Each view lists only its own things; the finds are on the globe in Land too. A new player has no Travel view until there is something to travel with or to.
- **A card says what a thing is and has only the keys that do something to it.** Waypoints get Edit, Hide and Delete there (Edit and Delete stood on the
  globe under the mark, the Waypoints key at the left; the waypoint menu is still in the pause menu).
- **Travel replaces the "Where to?" page** a ship's map key opened for some hours: each world has its minutes or what is missing in the list, its card the
  picture and Fly here.
- **A card says a thing in a few words** (the developer, of a card that told a trip in three sentences: "too much text keep it concise"): each line one
  fact of at most 40 letters behind a little sign (a clock, a canister, a warning), and only when it matters: nothing on air that is fit to breathe, or
  while a suit is worn. How flying works is not explained there.
- **Everyone's map knows every ship and the station** (`ToClient::Places`, once a second when one moved; PROTOCOL 0x7A_0032): the ground they stand on may not be
  loaded for a client. A ship is on it once it has flown or somebody sat down in it; until then it is only blocks.
- The mouse works the map; at a helm the number keys still pick a world without it (the page's arrow keys went with it).
- From the map things are looked at, not worked, for now; a relay satellite may open that later.
- Words, boxes, drawing and clicks still have one order (0476): `places::sheet` makes the keys, and the rest goes by them.

Mission control followed as a view of its own, below; cargo routes and drones came with it.

### Mission control is a view of the map (ADR 0657, 2026-12-24)

One of the later steps the developer said yes to. The map has a sixth view, **Launches**: every launch gantry with its state, what flies, the satellites
(moved here from Travel), the landing pads and the station. Mission control's own window is gone; using the block opens the map here with its gantry picked. The panel
of the same text stays on the screens of instruments placed beside it.

- **A gantry is set on its card**: another world, picked from a list of only those in reach, the nearest in time first, a moon with its planet's name (37 worlds, so no button that steps
  through them), the satellite's orbit, launch now. A planned orbit is drawn on the globe while its gantry is picked.
- **Who may set it**: a player at a lit mission control within 96 m of the gantry, or from anywhere with a relay satellite over that world. This is the rule
  of the first step ("the map only looks at machines until a relay satellite"). The card says which of these is missing.
- What a gantry lacks is a line each, at most four and 40 letters.
- The view shows once a gantry stands, something flies or in creative; the map asks once as it opens. Server `launches.rs`, once a second to whoever looks; client
  `launches.rs`; `ToServer::Launches`, `ToServer::Gantry`, `ToClient::Launches`. PROTOCOL 0x7A_0037. It replaces the
  buttons of 0578 and 0611 (`ToServer::Choose`), not what they set.
- **Left out of the map**, still on the screens beside mission control: each satellite's own height and time left (the card says when the first of a kind
  runs out) and the speeds along an orbit.
- **Cargo routes are its gantries**, not things of their own: a gantry that belts keep filled is a route. On its card a player stops its launches and lets them
  go again (a full rocket then waits, and its lack is no news), and with two or more landing pads on the world it flies to, picks the pad. A picked pad that is
  full is waited for; one dug up, or another world picked, and any pad will do again. Not picked: the one with the most room, as before. The system view
  draws a dotted line for each pair of worlds with a route, amber when all of its routes are held up, and what flies as a dot along it.
  `<save>.space` version 6: the gantries stopped and the pads picked come last; older ones still read.

### A camera drone is found and looked through from the map (ADR 0658, 2026-12-24)

The last of the approved map steps. The Land view lists every camera drone under its world with its battery and who uses it. **Look through it** on its card gives its view:
at a drone console with power in reach, or from anywhere with a relay satellite over the drone's world, the rule of mission control. Without
a console the wheel goes only through the drones a relay reaches, and the view ends when that satellite is gone. Not at a ship's helm. This adds to 0566 (the console works as
it did). The drones are `ship::Place`s, told once a second to everyone, their battery in steps of 5 % so that a charging one is not news each second.

### A landing spot is picked on the map (ADR 0638, 2026-12-23)

One of the later steps the developer said yes to ("all of them"). At a ship's helm a click on the ground in the Travel view is a place to land, on the
world the ship is at or another; home, a waypoint and a standing ship have the same key on their cards.

- **The ship comes down on the nearest even ground**, looked for within 48 m of the click (`engine::site`): nobody can click a level square metre from
  orbit. The map looks as the server does and shows the place found as a disc as wide as the hull turned any way, green, amber on water, red with how
  uneven it is. Where nothing is even, as for a ship some 14 m wide or more on a moon, it takes the least uneven place there (2026-12-26; before, where it was told to). On a world whose ground is not in yet the look is done on arrival.
- **The flight is `ships::bound_at`** (bodies-and-orbits.md, "A ship lands on the place its pilot picked"); `server::sites` moves its place to the even
  ground once that land is in, before the hop turns there. The search counts its work, not its time, so it is the same on every server.
- **The map says what it takes before the ship goes**: minutes, or "Too little fuel" with what is missing and no key, asked of the server with the same message
  (`ToServer::Land`, `go` false). The map closes once the server has the ship on its way.
- The place the ship flies to is the server's word (`ToClient::Site`) and stays on the map, cyan, also for a pilot who comes back.
- Only land on the player's own map can be picked in survival, as with waypoints.
- On the way between two worlds or on the hop nothing can be changed, as with any trip. A hand on the stick, another trip or calling it off drops the place.
- PROTOCOL 0x7A_0036, with the rest of that night. Claude's pick, not judged yet: 48 m.

## Interface scale Auto, clearer words and UI sounds [0274, 2026-11-28]
The developer: "text can be a small bit bigger", "add GUI scale setting like in minecraft", "make gui scale auto by
default", "find more text to colour code or have make more sense thing like the seasons". The interface scale gains
**Auto** and has it by default: the window's height over 1080 to the nearest half, never under 1 (1080p 100 %, 1440p
150 %, 4K 200 %), so the pixel font keeps whole pixels; a settings file still at the old default 100 % moves to Auto
(file version 3). Small text (hints, tooltips' lines, the viewer's) is drawn at whole font pixels, as large as body
text (`hud::SMALL`); the compass's in-between winds stay smaller. A window's hint wraps to the panel's width. Colour
carries meaning: the felt temperature dark blue when cold, grey from 10 to 30 °C, a bright deep red when hot (`nav::temp_colour`), the season early, mid or late in its
own colour (since 2026-12-25 its middle is where looks, plants and crops have theirs, `sky::season_told`: a new world starts in mid spring or mid autumn), the tropics said as such (`nav::season_tag`), a furnace's heat as glowing metal, a tool's wear green, gold,
red, a furnace's work green when working and red when too cold, its fire red in its last 5 s; Terra's name a deeper green. Words say what they
mean: "Uses left: 34 / 40", "Worn: +27 slots", "Needs a workbench", degrees with their sign. The inventory sounds:
a soft tick on hovering a slot or button, a knock up on a lift, down on a set-down, a swish open and closed, a tick on
the viewer's buttons (`data/sounds.toml` `ui.*`). The research behind it: `docs/research/ui-attention.md`.
Alternatives rejected: Auto in whole steps only (1440p would get 100 % or 200 %); a scale by width (an ultrawide
screen would draw a giant HUD).

### Words over marks, marks over the world (ADR 0705, 2026-12-26)
The developer's call: "make text go over everything also waypoints" (a waypoint's tag covered the cockpit's text). The 2D layer is
laid from the back, whenever each is drawn (`hud::Under`): what is part of the world (signs' writing, satellites, a ship's
way), the screen's glows and the dark of sleep, the blocks in the hands, the marks on places (waypoints, names, leaks,
telescope and signal frames), then every word and panel of the HUD. A waypoint's tag also stops under a ship's strip.

## The body and the world tell what the HUD told [0276, 2026-11-28]
The developer picked five diegetic ideas of the round's list (2, 4, 5, 6, 8). The HUD's numbers stay; the world says
it as well. **Low health** (from 40 % down, full at 10 %, `body::hurt`): the ape limps (every other step 25 mm
heavier, leaning to it), its heart is heard (`heartbeat`, a 0.9 s loop, louder the worse) and the screen's edge
darkens blood red, beating with it (`hud::edge_glow`). **The felt air**: from -2 C the edge frosts pale blue (full at
-20), from 35 C it glows orange (full at 47), beside the breath and the shiver already there (ADR 0263, 0266).
**A furnace glows by its heat**: the server tells everyone each furnace's heat in 25 C steps (`ToClient::Heats`,
appended last, a cold or gone one as 0; every warm one on join), and the model's working light takes glowing metal's
colour, a third as strong at 300 C to twice at 1500 C. **Recipes in the journal**: every made item has a page
under RECIPES, "How to make <item>", known once the item has been in the slots; its text every way it is made
(`Journal::with_recipes`, saved by name as every entry). **A tool wears down**: the tool in hand's head ends
shorten toward the head as it wears, to 40 % at worn out (`models::worn`), first person.
Alternatives rejected: the furnace's heat by its window only (the glow is for those who pass by); a recipe learned by
crafting it (no record of crafts per ape; having the item is the journal's own trigger).
Shortcuts: the third-person figure's tool keeps its shape; the wear shortens heads across x only (every tool's now).
## The UI at any window size [0279, 2026-11-28]
The developer: "Have all our UI be dynamic so it doesn't matter what resolution u have or if u drag the window size
around". One scale for the whole UI from the window's size and the setting (`settings::ui_scale`): Auto is the window
over 1920 x 1080, its tighter side, to the nearest half, at least 1 (as 0274 on 16:9; a tall window goes by its
width, an ultrawide by its height). Auto or a chosen scale is then held to the largest half step that leaves the UI
at least **1024 x 600** of its own pixels (`UI_MIN`, as Minecraft's GUI scale is held to what fits); a window smaller
than that draws the UI smaller by what it lacks, so every screen is laid out only for 1024 x 600 and up, of any shape.
Every layout is computed from the current size each frame. A played window is resizable (it was not); a resize keeps
the pointer over the same pixel, remakes the surface and the scene's targets at the render scale (0272). The menu's
rows come in from 96 px only as far as the widest fits, its hint wraps to two lines; the map's globe fits the shorter
side. `acts=` gains `size:<w>:<h>` (the window resized, off-screen too); a filmstrip of a resized run takes the
tallest frame's height. Tests: `ui_fit.rs` paints the hotbar, every menu and settings page, chat, F3, the bug form,
the loading screen, the journal and a guide, and the inventory's test lays out every screen, at 17 window sizes
(1024 x 600 to 5120 x 1440, 1080 x 1920, 300 x 200) times every scale choice: no text off the screen, every box on it.
Replaces: 0274's Auto by height alone.

## Sound device, press-once sprint, an FPS counter [0280, 2026-11-28]
The developer picked these from a list of settings most games have and this one lacked. **Sound device** (Sound's
first row, `sound_device`): 0 the system's default, k the k-th of the outputs the card's thread lists
(`audio::pick`); the row shows the device's name, and a change opens the card again on the new device (the old
thread closes as its sender is dropped). A run's JSON lists the outputs (`"devices"`). **Sprint** (Controls,
`sprint_mode`): hold, or press once, which latches until the walk ahead stops (`play::sprinting`), the zoom's
pattern. **FPS counter** (Display, `show_fps`, off): the 240-frame average F3 shows, at the top right without F3.
Alternatives rejected: storing the device's name (settings are numbers; the Monitor row counts the same way);
a latched sprint that only a second press ends (running into a wall would keep it on).
Shortcuts: a device plugged in ahead of the chosen one in the system's list moves the choice; the list is read when
the card opens, so a device plugged in later shows after the next change of the row.

## The playtest menu (F10)

- Action `playtest`: the clock goes to the row's moment with `/time set`, the player to where it is seen with `Move`,
  with a line saying what, when and which way to look [0036]. shortcut: a row reads the client's clock, a little off
  under a time warp [0036].

### Spectator mode, and the playtest menu rebuilt on the orbits' own times [0202, 2026-11-24]
The developer's calls (2026-11-24): F10's rows are the sky's sights only, the old set-ups removed: the eclipses and
Luna's eight phases, each found in the world's own orbits forward from now (`sights::find`, `World::pose`: nothing is
posed by hand, ADR 0177, 0181), within 3 home years. Rows: Sol totally and partly hidden by Luna from Terra (total: where
the line from Sol through Luna meets the ground, 20 s early; partial: a line-up whose axis misses Terra, at the place
with most of Sol hidden where Sol is 5 degrees up); Luna totally or partly in Terra's umbra (her centre and four limb
points; seen from under her); Terra over Sol from Luna's near side; the gas giant's moon over Sol from the giant's
cloud tops (a ring if its disc is the smaller); each phase at its elongation (0, 45 ... 315 degrees), from the darkest
sky with Luna 20 degrees up, a month whose phase falls in an eclipse passed over. A row puts the player 40 m over the
place (over the trees; an eclipse of the sun's eye on the shadow's axis at that height, `sights::stand`, and its line
gives the share hidden from the eye), the head tilted up to the sight, and a survival player into spectator mode, so the sea does
not drown and the ground does not hide it (Claude's call, from the shots: a survival player sank under the sea and a
lunar eclipse was watched from inside a tree). No annular row for Luna: from no ground on Terra does she look smaller than Sol (the
sun is sized for a perfect total, ADR 0041). And spectator mode, as Minecraft's, a mode of `/playmode` (the developer:
`/playmode spectator`, back with `/playmode survival` or `creative`; anyone may, as every command): the server's state per
player, not saved (a save keeps where leaving would put the player, so no format, save or hash changes); its steps are
`phys::ghost_at` (along the look at the flight speed, the wheel's, through blocks and fluids, no gravity, no box, at
the input's own time on both sides; held `GHOST_FLOOR` over the body's bottom layer); its edits, digs, bucket, takes,
item moves, strikes, crafts, uses, choices, drinks, creative toggle, `/give`, `/place` and `/structure` are refused
(kept: `Move`, which F10 and teleports use, and `Hand`, the hotbar slot only); going into it ends a held dig and a
drink. It is in no cell (an edit, `/place`, `/structure` or a fall may fill where it hangs), picks up nothing, takes
no harm, hunger, thirst or breath, learns nothing, and no other client is sent it in `Players`. The world round it is
kept loaded and simulated as round a player, and the herds near it are kept awake, but they do not react to it (no
fleeing, no targeting: it is not one of their players; the overseer's call, 2026-11-24). It is told with
`ToClient::Spectator(bool)` (the last variant). Leaving it (by command, and what a save or a takeover by its own name
keeps) puts the player standing on the open ground of its column (`phys::open_ground`: the first solid from the sky
down, so not in a cave nor in the air, swimming on water, unhurt); over lava, a gas body or in space (over two body
radii out), the open ground where it went in, else that place. The HUD drops the bars, the held block, the hand, the
aimed block's outline and look-at panel, and footsteps; the crosshair and hotbar stay.
Alternatives rejected: `/spectator` as its own command (the developer chose a mode of `/playmode`).
Replaces: 0036's eclipse rows on `nav::next_eclipse` and the playtest set-ups (light, bars, death, flight, Luna).

## Play-test fixes of 2026-11-11 evening (mixed batch)

- (also rendering-and-lighting.md) Drawn quads grow by 1 mm (`DRAW_GROW`, shader.wgsl `vs`) to close pixel holes where a
  merged quad's edge meets neighbours; `o.local` keeps the exact corner so textures do not slide [0041]. `texel()` hashes
  the grass fringe by the column along a side (sides facing +-j had the u axis as height) [0041]. The selection outline's
  corners are placed as `place` does (`hud::ghost`, test `a_ghost_sits_where_the_mesh_draws_its_block`), the real frame
  size rides in `opt.zw`, and the overlay's uniform structs match shader.wgsl (the missing `ctr`) [0041]. Lamp light:
  `3/(1+d^2/4)` to 12 m (`LAMP_R` 12 in shader.wgsl and gpu.rs, grid list 7^3 cells a lamp) [0041, later changed: checked in
  code, `LAMP_R` is 24.0 in `crates/client/src/gpu.rs`]. A run other than play reads `settings=` when given [0041].
- (also sky-weather-and-water.md) `NIGHT_GLOW` in `sky_colour`: in air, at night, a faint blue brighter towards the
  horizon; the fog's horizon colour (frame.rs `haze`) adds the same glow. Luna orbits at 2.83 Terra radii in the old data
  (see Luna below); stars stay fixed in space (flying 328 m/s round a 4 km planet turns the sky 4.5 degrees a second)
  [0041].
- (also bodies-and-orbits.md, sky-weather-and-water.md) Luna: `data/bodies.toml` gives Luna `size = 3.7` and `orbit =
  60.0` (instead of `n` and `orbit_min`), Terra `sun = 23500.0` (the sun's distance in its radii). `engine::bodies::columns
  (i, n)` gives Luna's columns: n / 3.7 to the next 32 (1664 under 6144; 416 / 832 / 3328 / 6656 under 1536 / 3072 /
  12288 / 24576); `moon=` overrides it and a save keeps the `moon_n` it was made with. `Sky::new` derives the sun's
  radius so that from the ground under Luna at a new moon the sun is `SUN_UNDER_MOON` (0.95) of Luna's size; `Sky::new`
  asserts the moon clears the planet's ground. On the 4 km Terra: Luna about 1150 m radius 255 km out, the sun about 435
  km radius 99.7 Mm out. Test `luna_is_a_fixed_part_of_terra_and_just_covers_the_sun`. `MOON_AT` 10,000 km and the
  inertial origin -10^10 m so no body's frame (1.5 x its sphere of influence) reaches another's at any size. Axial tilt
  of Luna's orbit 2 degrees. Terra stays G on every size, Luna's `surface_g` is G times the radius over Terra's (one
  density), so a jump on Luna is about 4.4 to 4.66 m [0041, amended 0132]. Eclipses over 10 years: 19 solar of 34 new
  moons, 11 total somewhere; lunar blood moons about two minutes [0041].
- `sky::DAY` is 1800 s (a 30 minute day); month (16 days), year (54 days) and the sky's period (432 days) are counted in
  days; clock hours, `/time set` and F10 follow `DAY`; fixed views stand at time 0, 9 am (also sky-weather-and-water.md)
  [0041].
- Saves: version 6 added with the moved frames (a player on Luna in an older save is moved with its grid; one in space goes
  to the spawn keeping what it held) [0041]. (Superseded by later versions; see multiplayer-saves-and-data.md.)
- Luna's chunk tree: roots come from the power of two in its columns (1664 is 13 x 128): kept, no column count near 3.7
  has a small odd part; a root grid that can coarsen past the power of two is a follow-up [0041].

### Play-test fixes of 2026-12-12 morning [0457, 2026-12-12]
The developer's F9 reports of 08:59 to 09:30 UTC, each a call of taste or a rule:
- **A blow knocks back** (`phys::knock`): an animal hit, and a player bitten, is thrown away from the one that struck
  it, `herds::KNOCK` 7 m/s fading over about a metre and a half (`phys::Player::push`, in
  `ToClient::You` so the client predicts it), less for a large animal; the walk does nothing while it lasts. Not swimmers, not someone seated, and never from a fall, hunger or
  the weather.
- **Held eating**: the place button held with food in hand eats one after another (`play::eats_on`) until hunger is full.
- **The screen's cold and hot edge** follows the body's core (`body::core_edge`), seen from half a degree before it
  harms; the felt air alone no longer draws it.
- **The outline** is red only for a held dig shape of more than one block. **Cracks** on a block drawn as a model lie on
  the model's own pixels (`models.rs` `cracks`, shader_models.wgsl `model_cracked`), not on a cube round it.
- **A cut plant's yield falls to the ground** as a dropped stack; it no longer goes straight into the pack, and a full
  pack no longer stops the cut; in creative nothing falls, as from a dug block. Loose pick-ups still go into the pack.
- **What comes to lie in the world is seen a second** before anyone picks it up (`DROP_WAIT`: dug, blown up, cut,
  spilt, a chest's or a dead ape's things); a thrower still waits two. What a chute or a belt carries does not wait.
- **A gain is heard** (`inventory::gained`): one, a few (2 to 7) or many (8 and more) at once have a sound each.
- **Wind on effects**: a row of `data/effects.toml` has `wind`, its share of the air's motion (0 to 1, 1 when left out);
  flames 0.12, smoke 0.4, a torch's flame 0.06. A campfire's light stands at its flames' middle (a model's `light`
  point), since a light on the ground only grazed it.
  Fire is orange and yellow: a palette ramp `fire` for flames and the campfire's light, the torches' light warmed to it.
- **Smoke is a plume**: smoke, steam, ash and a meteor's trail live longer, climb further (a fire's some 15 m) and widen,
  and every billow thins out all its life long (`puff_left`), so it fades into the air rather than ending.
- **More copper at the surface, in smaller pieces**: copper gravel 160 bodies of 300 blocks (40 of 500) with nuggets
  lying over it, copper caps 48 of 1500 (12 of 4000). Bodies are worked out from the data, not kept in a save, so this
  moves copper in existing worlds too; client and server must be of one build.

### Idle: a resting breath, animals looking about [0270, 2026-11-28]
Standing still, the first-person head rises and falls with a slow breath: 2.5 mm either way, a breath every 4.2 s, a
third of that sideways at half the rate, faded out as the walk's bob comes in (`body.rs`, under the Head bob
setting). A standing animal with nobody to watch (ADR 0269) looks about: held turns of its neck 3 to 8 s long, half
straight ahead and the rest 0.3 to 0.9 radians either way, from a hash of its id and the hold's number
(`watch::glance`), eased like the watch. Other players' figures get no idle glance: their head shows where their
player looks.
Open: a figure's idle beyond its clip (weight shifts); ears and tails.

## The telescope

### The telescope is an item that narrows your own view [0316, 2026-11-30]
The developer's call (bugs/2026-11-30_19-20-07): the telescope is an item (`telescope` in data/items.toml, three
copper ingots in a column at the workbench); in hand, the place button held looks through it: the player's own field
of view narrowed 8x (`play::GLASS`), the wheel 1.25x a notch within 2x to 64x, kept between looks, the mouse turning
as much slower, the hand not drawn. A narrowed view rather than a moved eye, so it works wherever you look, the sky
too. The dev telescope (Z) stays as it was for spectators and creative flight.
Open: a glass lens in its recipe once glass can be made; far land is as coarse as the stream has it there.

## The offhand

### The offhand: a second held slot, F to swap, drawn in the left hand [0321, 2026-12-01]
- The developer's call (bugs/2026-11-30_18-41-54): "add a offhand feature like mc".
- `items::OFFHAND`, a slot after the clothes (`SLOTS` one more, on disk and on the wire); it takes any item. A save
  of before (its slots ending at the clothes) loads with it empty. `count` and `take` reach it after the ape's own
  slots; `give` tops up a stack of the same item there first (a pick-up merges into it) but never fills it when
  empty (the developer, 2026-12-01).
- F (Keys page, `offhand`; act `offhand`) moves the hand's stack into it (a swap when it holds another item, a
  merge onto the same) or, with the hand empty, its stack back. The inventory shows it right of the hotbar under
  the crafting column, headed Offhand (creative's over the Pack slot); the HUD a pane of its own left of the hotbar
  while it holds something.
- What it does: nothing is placed from it (the developer, 2026-12-01: blocks and torches there stay in the hand); a
  torch or lamp there lights the world as one in hand (the hand's light first). Drawn still in the
  left hand in first person (a model at the hand's place mirrored, a block as the HUD's cube at the lower left) and
  in the left hand of the figure others see: `net::Player` gains `off: u16` with the roster (the wire's Player
  changed: client and server together).
- Open: a shield (no such item yet: blocking wants a damage model of hits from the front first); using a tool or
  food from the offhand; F onto the same item merges instead of swapping (the review, 2026-12-01).

## The bucket

### Held right click scoops; shift and right click pours [0432, 2026-12-09]
The developer's call: with a bucket in hand, right click scoops the fluid aimed at and, held, scoops again every
0.25 s until the bucket is full; only shift and right click pours what it holds before the face aimed at, so a
click meant to scoop never empties it (`play::bucket_press`). The server judges each request as before (reach,
a full bucket, a spectator). A pour that falls (water let go high up) lands after sqrt(2h/G) (`Server::pours`),
booked as removed while it falls so the water ledger holds; the pourer sees it fall (effect `pour`).
Replaces: 0217's right click that poured a full bucket.

### A bucket holds any liquid in its payload; too hot, it melts; a steel bucket [0494, 2026-12-18]
The developer's call: a bucket kind (an item row with `melts`: the copper `bucket`, 1085 C, and the new `steel bucket`, 1480 C,
steel's freeze in data/fluids.toml; three steel plates at the workbench) scoops any fluid. Its payload holds which, how much and how
hot (`items::bucket_payload`: bits 0..32 the units, 32..40 the fluid's kind, 40..56 the heat + 300 C; 0 is empty), read by
`Items::held_fluid`; a scoop onto what it holds mixes the heats. No item rows are made at load, so live reload and `Items.hash` hold.
Water in the copper bucket is still the `water bucket` row (payload: its units, as before), so its recipes, the boilers, pipes and
old saves are unchanged; water in the steel bucket rides in its payload and pours into a formed boiler's casing as the row does.
Scooping a fluid whose heat at that cell (`Liquids::temp_at`, else its pour heat) is at or over `melts` destroys the bucket and what
it held (items, matter and water booked); the fluid stays; chat says "the bucket melted in the lava". So the copper bucket carries
water, oil, molten tin, lead, aluminium and bronze; the steel one those and lava and molten copper; neither molten iron,
iron-nickel or steel. The tooltip names a bucket kind's fluid and heat ("Holds 1000 / 1000 mB of molten tin at 300 C"); it is drawn
as its water bucket at its fill (the copper row's models, "steel bucket of water" for steel), not tinted: a model's parts take no tint.
A sorter's filter compares what a bucket holds too (`Items::alike`: the same item and the same fluid, any amount; a tool's wear is
no matter): an empty bucket's filter takes no full one, a bucket of water's only buckets of water.
A grid recipe that takes a bucket (the portable boiler's pail) does not match one holding a fluid (`Recipes::matched`).
Alternatives rejected: an item row per bucket and fluid made at load (ids after the file's rows moved as rows were added, so live
reload refused them; the hash ignored fluids.toml).
Replaces: 0217's refusal of a fluid too hot for the bucket; ADR 0485's filter by item alone.
Open: a poured melt takes the sim's heat, not the payload's; the recipes and the steel boiler's water take the water bucket row only;
a tint of the fluid's colour; an effect when a bucket melts.

### Clothes and armour round the ape: armour in slots of its own, cold through metal [0479, 2026-12-17]
The developer's call (from a picture of another game's character screen, "the layout, not its look: we keep techy stuff"):
- The ape stands in the middle of its panel with what it wears in a column at each side: down the left the cap, shirt, trousers and
  boots (`head`, `chest`, `legs`, `feet`); down the right the pack, then a chest plate and leggings level with the shirt and trousers.
  An empty one shows a faint cyan outline of what goes in it. Under the panel: warmth and armour, and in the inventory health and hunger.
  Creative's screen has the same panel, the offhand under it.
- **Armour has two slots of its own** (`chest armour`, `legs armour`; four since 0481), worn over the shirt and trousers; the cap's and the boots'
  slots are shared, a helmet or copper boots go there. Seen by others the armour hides what is under it. The slots come after the
  offhand (`items::ARMOUR_AT`), so a save of before keeps its offhand; a chest plate or leggings it wore in the clothes' slot moves
  to its own when loaded. Protocol 0x7A_0015.
- **Metal keeps little cold off**: the copper set warms 0.5, 1, 0.5 and 0.5 C (was as warm as leather, 2, 5, 3, 2); the cloth under
  it does the warming. Its armour is as before.
Alternatives rejected: armour and clothes in one slot each (the old way); metal that makes the cold worse (a sign change in warmth).
Replaces: 0298's four worn slots in a 2 x 2 under the ape; 0402's copper armour as warm as leather.
Amended by 0481: the helmet and boots have armour slots of their own too, the pack under the ape.

### Four armour slots, worn armour as plates [0481, 2026-12-17]
The developer's call ("add a helmet/boots slot for armour actually, and have the pattern on armour be different since it's ugly"):
- **Armour has four slots** (`head armour`, `feet armour` after 0479's two), down the ape's right level with the cap, shirt,
  trousers and boots they go over; every helmet and metal boots wear there, none in the clothes' slots. Seen, each hides the piece under
  it. The pack's slot moves under the ape, the offhand beside it, the stats beside those. A save of before keeps its slots and moves a
  helmet or boots it wore in the clothes' slots to their own. Protocol 0x7A_0016.
- **Worn pieces have parts of their own** (painted skins, two rounds of patterns, were "cheap"; this was "fine"): armour a collar, a
  belt with a brass buckle, a ridge down the breast, layered shoulder plates with a rivet, thigh and knee plates, a helmet's brim and
  crest, toe caps and cuffs; iron's and steel's heavier (a third shoulder plate, a belly plate, side plates on the thighs, a double
  brim) than copper's. Clothes: fibre a rope belt, collar and ties, leather shoulder pads, laces, a belt, knee patches, a hat band,
  soles. Each is sized from the look's own part boxes, so a gorilla's belt goes round a gorilla; nothing down the front where a box
  stands out of it (an orangutan's belly). Every face is shaded through a ramp from a cool shadow to a warm light; metal with a shine
  and a lit upper edge, leather stitched down its front's large panels, fibre with soft folds. The items' own models are unchanged.
- **Models get a warm fill** on the side away from the sun, a fifth of its light at most by day and only where one ray finds the sun
  (`fs_model`; none in a cave or under a roof): a figure's shaded front was a flat cold blue under the sky's light alone. Not yet
  told apart in orbit, where nothing throws it back.
- **The inventory draws rather than writes** ("everything in the inventory icons instead of text"): the headings (clothes, armour,
  pack and its slots, hand, hotbar, the ground, the crafting grid) are cyan outlines; the body's temperature (a red thermometer, the number
  coloured by the core sign's level, icy to hot), armour (an iron-grey shield), health and hunger an outline and a number each, in a
  column under the clothes, a size up and spaced (the developer: "less smushed together and a bit bigger"); by the clothes' heading
  the felt temperatures they keep the body comfortable in (`vitals::COMFORT`, its cold end lowered by their warmth), e.g. "7° - 30°".
  The pack's slot sits under the armour, the offhand left of the hotbar (in creative in the ape's column, level with it); no pack worn a large faint pack; the mouse's hints behind a mouse outline at the panel's foot, shown on hover. The
  offhand sits left of the pack under the clothes. Creative's category names and the block windows' headings stay written.
Replaces: 0479's shared cap and boots slots, the pack at the top of the right column; 0402's banded worn copper; the written
headings, stats and hints of the inventory.

### Waypoints: a list of all of them from the map and the pause menu [0533, 2026-12-20]

From the developer's report bugs/2026-12-20_12-22-26: "add a waypoint menu where u can interact with all ur waypoints".

- **The waypoint menu.** Pause's Waypoints row (and, until One map, a button of the map) opens the same
  page: every waypoint, nearest first, each with its icon in its colour, name, distance and body, and a Hide/Show
  button beside it. New waypoint here makes one at your feet (in space it says so, as Mark my position) and opens its
  page with its name being typed; a click on a row opens that waypoint's page; a right click or Delete removes it;
  Back or Esc returns to where the list was opened from (the map or the pause menu). Done, Delete and Esc on a
  waypoint's page return to the list when it was opened there, else to the map.
- **The map still makes and edits them** (0476); the list adds New waypoint here as a second way to make one at
  your feet. The list sorts when it opens, not while it is open, and clears the map's picked waypoint since its
  index changed. Left or right on the keyboard's row hides or shows it. Data and file format unchanged.
- Not built: groups, sorting by name, sharing one in chat, waypoints kept for a remote server.

### The map's Factory view: what is made, and which machines stand still and why (ADR 0592, 2026-12-23)
The production overview is a view of the map, not a screen of its own (the developer's call, 2026-12-23: the map is one screen with many
uses): the view `Factory`, or P, which opens the map on it close to the player. Beside the globe: how many of the body's machines work; those
that stand still in rows by reason (no power, too little, no shaft, no fuel, unlit, too cold a fire, no water, no input, full, no recipe, too hot, no vacuum, wrong air,
no sun, nothing left to dig), the most machines first, five at most; and what is made and used a minute, the most first, as many as fit
(numbers by the hundred are what the developer calls clunky; the wheel goes through the rest since 2026-12-26, below). A click on a row shows its nearest machine on the globe and marks it in the world until one is there.
- Counted: what furnaces, machines, drills, quarries, borers and harvesters make and use. Not hand crafting, building, launches, or fluids in pipes.
- A minute is the last one, but for an item of which under 50 moved in five minutes, which shows the five minutes' average.
- A machine out of input, fuel or room counts as at work for 10 s after it last made something. A fire furnace out of ore shows for 5 minutes, then it is a hand's.
- The server counts always (a hash an item made) and looks the machines over only for a player with the view open, once a second.
- PROTOCOL 0x7A_0031 (`ToServer::Factory`, `ToClient::Factory`). The minute's count is not saved: it fills again after a load.
- Belts are not listed: one without power shows at the machines it feeds.
Open: ships' own machines in flight; a body nobody went to since the server started says only that it stands still.

### An item over time, behind a click in the Factory view (ADR 0706, 2026-12-26)
A huge factory has some sixty items and the panel showed six, of this minute alone: whether steel grew or fell since an hour ago, or how much was ever
made, could not be seen. The first look stays as it was (0592); what is new waits behind the wheel and a click. Claude's choice in the swarm round
the developer asked for, not judged by them yet.
- The wheel over either list goes through it; a bar at its right says where one is. What machines made once and do not now stands last, with no rate.
- A click on an item opens its page in the same panel: made and used a minute, made in all, a graph (made as columns, used as a line) over 10 minutes,
  1 hour or 10 hours in 60 points each, and the machines that wait for it or are full of it. The last point is not over: it stands at its pace so far.
- The server keeps three rings of 60 points and two totals an item and body (`engine::output`), filled every 5 s from the minute's count, and saves
  them as the named part `output`. Its seconds are its own: setting the world's clock moves nothing. A graph is sent only of the item asked for.
- PROTOCOL 0x7A_004A (`ToServer::Factory::item`, `Overview::graph`).

### Power has its page in the Factory view (ADR 0719, 2026-12-26)
The view said only what was drawn now. Whether a factory lives on its batteries, what eats the power and since when took a screen a network and a walk.
Claude's choice in the same round, not judged by the developer yet.
- The watts at the panel's top right are a key to it. It stands there once something makes, takes or stores power; a stone age base sees nothing new.
- The page: made, used and stored now, with how long the stores last at this pace; the graph of an item's page, in watts; the five kinds of machine that
  take the most, and under them at most two rows of machines with no power or too little, which a click shows on the map. Used turns red, with what is
  asked under it, when it is less than is asked.
- All networks of a body count as one. Which of them is short is what the red rows and a screen block are for.
- Kept as the line of item 0 (`output::POWER`) in kJ, so the save's part `output` needs no change; the server adds each body's step once a second.
- PROTOCOL 0x7A_004C (`Overview::power` and `grid`; `ToServer::Factory::item` may be 0).

### Who makes and who uses an item (ADR 0724, 2026-12-26)
An item's page said that iron ran short, not where it is made, nor what eats it, nor whether more smelters would help. Claude's choice in the same round,
not judged by the developer yet.
- Under the graph, side by side: the two kinds of machine that make the most of it and the two that use the most, how many of each worked in the last 5 minutes
  and what they do a minute together; "(+3 more)" counts the kinds left out. A click finds the nearest, as a row of the machines that stand still does.
- "Too few make it: build more" only when it is true: every machine that made it works, none of their kind stands still, next to nothing is left over and
  another machine waits for it. In any other case the trouble is power, room or a belt, and the rows under it say which.
- A kind's numbers are counted by kind in the same buckets as the item's (`Count::kinds`), so they add up to the number above them.
- What one machine makes a minute stands in its recipe and in its window (at full power there), so how many are needed can be planned.
- On the wire: `Overview::parts`, for the round that joins it.

### A step of a plan laid out as a blueprint (ADR 0741, 2026-12-26)
The plan said "9 x induction furnace, have 3", and then the player set each furnace, belt, sorter and funnel down by hand, the same row every time. Claude's
choice in the swarm round, not judged by the developer yet.
- "Lay out" at a row of the plan gives the machines still missing as a blueprint in the hand (`engine::lineup`): turned, set down, kept, shared and undone like a
  copied one. It only makes ghosts: every block is paid for, by the player's own hand or by robots.
- Since the same day a step brings the missing steps before it along ("A plan laid out from the ore on"). Each line has one shape: up to two ingredients come along one belt, a lane each, past a sorter at every machine, and what is made leaves on a belt
  behind them; with three or more each machine has a chest of its own before and behind it. The chests stand at the ends, so a belt of the player's own can take
  their place. An assembler has its recipe set.
- All of it touches, so one cable powers it, and nothing lies under the ground, where ghosts would meet rock.
- At most as many machines as one belt feeds and empties, or as fit in a blueprint, and sixteen where each has its own
  chests to fill; the rest is a second line.
- Only what runs wherever it stands: nothing for fires, sun furnaces, machines tied to a place or to one kind of air, or those that want a
  water loop, a vacuum pump or a clean room.
- No blueprint with a sorter can be flipped any more: a sorter gives to its left alone, so a mirrored one turned its back on its machine and fed nothing.

### Lines that meet in a plan laid out ([draft], 2026-12-26)
A plan of things made of two made things (copper cable, a circuit board, a pressure tank) came out as one half, with a chest to fill by hand for the other. Claude's
choice in the swarm round, not judged by the developer yet; it amends ADR 0746, whose one thing handed on per line was the shape's limit.
- Both are made there (`engine::lineup::tree`). The longer of the two ways comes in from the front, as before. The other's lines stand behind the machines they
  feed; their belt comes back along the west side, and what those machines make goes round by the east. No belt crosses another and none lies under the ground.
- As many steps back as fit in a blueprint, at most 24 lines; what is left out comes in a chest. No line has more machines than those before it feed.
- A part that two of the steps use is made in two places, once for each, so together that can be some machines more than the plan misses.
- Each chest has the name of what goes in it (one that takes three things or more has none): five chests can't be told in a line of text. So a blueprint now keeps the names of chests, those of the player's own too
  (as text in `blueprint::Sets::text`, so kept and shared blueprints stay as they are). A name goes with a new
  chest only: one that stands keeps its own, and copied settings leave names alone.

### A plan laid out from the ore on (ADR 0746, 2026-12-26)
"Lay out" gave one step, so a plan of five steps was five blueprints and four belts by hand. Claude's choice in the swarm round, not judged by the developer
yet; it takes back "a whole chain in one go would choose the player's factory for them": it is still only ghosts, and a lower row still gives a shorter chain.
- The lines stand one behind the other. The belt that empties one runs back to its start and is the next one's belt, so nothing crosses and nothing is
  under the ground.
- Of two missing ingredients both are made there since "Lines that meet in a plan laid out".
- Only what is missing: a step with machines enough standing is brought from there, and so is one of which some stand, for what those make has no way into the
  new line. No more machines of a step than keep the next line at work, nor than the one before feeds by one lane.
- What gives a second thing beside its own (a tank handed back, naphtha beside diesel) is never handed on: the second thing would stop the belt.

### An item's plan: how many machines for so many a minute (ADR 0732, 2026-12-26)
Changed by the developer the same day, on a picture of it: "Too much text. dont say the machine u need just materials u need". The page lists only materials
a minute now; machines, how many there are and "comes along from" are gone from it. "Lay out" stays, and still counts the machines itself. In the same spirit (Claude's reading) its key says "Materials", and an item's page
has no heading over nothing.
To build a line, or a bigger one, a player had to work out from sixty recipes how many of each machine it takes. Claude's choice in the swarm round, not
judged by the developer yet.
- "Plan how many" on an item's page in the Factory view: a number a minute by - and +, then each step down to what is dug: "4 x electric furnace", "40 iron
  ingot", and how many of that kind there are. A click on a row opens that item's page. On the map, as all overviews; nothing is built or set by it.
- Each thing is made as the planet's machines make it now; what nobody makes there, in the best kind of machine that stands there; else in the first the game
  has. So the plan never tells someone with bloomeries to use an induction furnace. A cast or a crucible's work needs a hand each time and is left out.
- By the work meant for the thing, before one that only gives it beside a rare ore, and never out of its own nuggets. What one work gives together (naphtha and
  diesel) takes its machine once: the other row says "comes along from the refinery column".
- Left out: fuel, power, the room for them, and how fast a drill digs, which hangs on the rock: ore is told as so many a minute. "have 3" counts machines that
  make the thing, also those at work for something else.

### What to mend first stands on top (ADR 0727, 2026-12-26)
When a big factory stopped, the Factory view told the reasons by how many machines each had: forty that wait for iron, above the one dry drill that caused
it. Claude's choice in the swarm round, not judged by the developer yet.
- Each row is followed from what its machines made last to the rows that wait for that, and on from there; a generator, reactor or steam boiler to the
  machines without power on its own network; and what gave a generator its last fuel to that generator. A row others wait for is red, says "holds up 34",
  and stands first; one whose machines all wait on another is orange, under them; then what is only full, then what a switch holds. In a ring of rows that
  wait on each other all are causes.
- It goes by items on the whole planet, not by belts: two factories that make the same thing count as one. Following each belt would cost more than all
  the rest of the view. So a maker is a cause only when at least half of those that make the item stand still: one worn-out drill of fifty is not.
- What each machine made last is saved (part `lasts`), or a factory that stood still at the save would have no causes after a load. An empty furnace names the
  ore it last worked, too.

### Robots say what they lack (ADR 0726, 2026-12-26)
A blueprint of hundreds of blocks stopped half way with no word: the robots lay at home, and only counting chests told that conveyors had run out. Claude's
choice in the swarm round, not judged by the developer yet.
- It is a reason like any machine's (`Why::NoInput` with the block), so the Factory view, the panel and the light of the station all have it, and the item's
  page lists it under what it holds up. No new screen, nothing on the wire.
- Told by one station a network, the one nearest to most of the blocks that wait, of the thing it lacks most of, and before the chests run out: what is
  laid out less what the chests and the robots hold. Its window has the number. Counted 2,048 blocks each half second, those just laid out first, so the
  biggest plan takes half a minute; what is built leaves the count at once.
- A station with cargo robots alone asks for builder robots when something is laid out in its reach, also what a hand is to fill.
- Not told: a request chest nobody can fill, as those stand empty by design, and blocks out of every station's reach.

### A card when the machines have made a thousand things (ADR 0725, 2026-12-26)
The developer wants to feel the impact of huge factories (2026-12-23), and nothing marked how far one had come. Claude's choice, not judged yet.
- Everyone gets one card when all machines on all worlds together have made 1 000, 10 000, 100 000 things (what drills dig is in it) and so on to a
  billion: some six cards in a long game, no reward. With nobody there it waits for the first who comes. Not one an item: sixty items would make hundreds.
- Found from the totals that are saved anyway (`output`), so the save does not change and an old world tells only what it passes from now on.

### Alarms from far factories (ADR 0663, 2026-12-24)
The developer's call, 2026-12-24: "Mars has no power" or "Luna's titanium stopped" reaches the player wherever they are, with one press to go there.
Calm by rule: one line a trouble, said once, and only its root. It is no screen of its own: the lines stand under their worlds in the map's Factory view.
- **Power:** a machine counts from the first time it had power, so half-built things say nothing. Out for 60 s: half or more of those asking dark is
  "has no power", fewer "N machines have no power", all together under half of what they ask "too little power". One line a body, with why its generators give nothing.
- **A line that stopped:** all of a body's steady makers of an item made none for 3 minutes, or half as long again as their longest pause of the last two hours, 30
  minutes at most. Steady: more made than fits in the machine since a hand was last in it, so what a hand feeds is never an alarm; a drill from 30 on.
  Full is no trouble (`Why::rests`); a mine with nothing left is.
- **The root alone:** what waits for an item that stopped on the same body has no line, nor has anything on a body with no power; it begins its own time once that one runs. Five lines a body at most.
- A line goes 30 s after its trouble. A right click on it lets it go until the thing has worked again (`ToServer::Hush`).
- The client says a new one once, as a card (`Notice`, `Tone::Care`), when its machine is on another body or over 300 m off, and not again within 15 minutes; a night on solar panels once a session. For 30 s the factory's key (P) then
  goes there: into the player drone standing there, else the map close over the machine, which is marked in the world.
- Cost with 10,000 machines on a cloud machine: 0.26 ms a look, one body every two seconds; 0.06 us a thing made (`ten_thousand_machines_alarms_cost`).
- PROTOCOL 0x7A_003C (`ToServer::Hush`, `ToClient::Alarms`). Saved behind the flags' bit 0: the steady makers, the machines that had power and what was let go of, so a
  factory that stood still at the end of a session says so in the next.
Open: a network switched off on purpose is told once, as any without power; machines aboard ships; an alarm across bodies names what is missing, not that the rocket with it did not come (the cargo route says that itself).

### Overlays: chosen on a page, on until switched off (ADR 0716, 2026-12-26)
F7 opens a page with a row an overlay (Power, Turning shafts, Pipes, Belts, Machines, Gases, Heat); what is switched on stays drawn over the world after
the page is closed, several at once, until switched off there (the developer's call: a screen to choose what to show, which stays visible when you leave
it). While one is on a pane at the left names it, says what its colours mean and which key turns it off: a player once met the mirror's grid by
accident and could not tell what it was. One set of colours for all (`engine::overlay::Tone`); marks show through walls at three tenths of their strength.
The server works out Power, Shafts, Pipes and Belts for those who asked only (`ToServer::Overlays`, a bit an overlay; `ToClient::Overlay`, changes
only), once a second, within 48 m, 6,000 marks at most. Nothing is saved: a visit starts with none on. Design: [`../design/overlays.md`](../design/overlays.md).
Rejected: a key an overlay (seven keys more); marks as lines alone (a machine without power did not stand out).
Replaces: 0337's F7 as the gas overlay's own switch and its legend (the gas is drawn as it was).

### Low blocks are walked onto, held digs go on, and Home is the player's own waypoint (ADR 0596, 2026-12-23)
The developer's calls, from the playtest of 2026-12-23. A solid block with a low model names its height `low` (metres, at most 0.47, `data/blocks.toml`) and a player
collides with that much of its cell alone, its whole footprint, and walks onto it as onto a slab; from
one a whole block beside it is still too high. A wall shelf hangs and stays a whole cell. Whole blocks and fences stay as high as
they were. Loose stacks carry nobody along; one faster than 2 m/s pushes who it hits on by some 8 cm. The dig button held goes on to the next block or
plant (a plant each 0.12 s; a block no sooner than 0.25 s after a plant, so a click on grass does not dig the ground). Shift with a block or a filled bucket in
hand places against a block that opens; with anything else it opens. A stack lifted from a station moves to an empty slot of the ape at once, so the wire
is as it was. Prospecting works in creative and wears nothing there. The server still tells Home; the client makes it a waypoint once for each
new place and keeps the last place told in the waypoints' file (`home|body|x|y|z`, a line older versions skip), so a hidden or deleted one stays so.
Open: waypoints, Home among them, are not kept for a server joined by address.

### The journal has a part a planet and moon; Space ends on Luna (ADR 0618, 2026-12-23)

The developer's report 39: the journal split by planet and moon, with the Space part ending at Luna.

- An entry's `age` is an age or a body's name from `data/bodies.toml`. Space runs from the satellites to the landing on Luna; what is
  done for a world, on it or with what it gives stands in that world's part. "Terra" holds the space elevator and its pod pads.
- The main path still runs through the file in order, across the parts. Entries keep their names, so ticks and saves hold.
- Two dozen worlds do not fit a row of tabs: they share one tab, WORLDS, with a list beside the map, planets from the sun outwards
  and moons under them. The tab opens the goal's world, else the first. A world without entries is not listed.

### Rare finds: something worth a walk, for a while (ADR 0729, 2026-12-26)
The developer chose, from six ideas for a more fun loop, finds that show up on the map for a limited time. What they are and every number is Claude's pick
(`data/finds.toml`, `engine::finds`, `server::finds`):
- One at a time in the whole world: the first after 10 minutes of play, the next 22 to 38 minutes after the last is over, counted only while somebody who
  has made copper tools stands on some ground. 450 to 1200 m from that player (less on a tiny moon), told in one card and marked on the map, the minimap
  and in the world, for 25 minutes; a card three minutes before the end. It never goes while a player is within 48 m. Left behind on another
  world its time runs out too, and its ground is put back when that world is next in.
- Never the same kind twice running. A **fresh meteorite** falls and leaves five `star iron`, hammered cold into a pick or an axe a third faster than steel
  (three each). A **crystal hollow** opens: steps down into a chamber of amethyst, some of it glowing, with six diamonds in its walls. A **rich vein** is laid bare: some
  130 ore blocks in a trench, one of the three newest ores the players know at home, elsewhere an ore of that world.
- Nothing comes within 100 m of anything built, dug, parked, dropped or of a player. A meteorite breaks up if somebody is
  within 50 m of where it would strike. Emptied of what one comes for, a find stays as it is; run out, a hollow's or trench's ground is put back as it was, unless
  something was built, parked or dropped there. A meteorite's crater stays, and what star iron is left in it turns to meteoric iron.
- Natural things only: places of the story (ruins, probes, camps) wait for the lore (the developer, 2026-12-23).
Rejected: a find for each player (two marks and two cards for friends who play together), and a loot chest (nothing in the wild makes one).
Open: how often, how far and how much, once played; what keeps a trip worth it once drills and robots dig.

## No longer holds
- 0199's felt temperature, 0218's season and 0077's coordinates always on the line under the compass, and 0030's heading in degrees: only what
  is new or harms ([draft, 2026-12-26] The top of the screen).
- 0298's clothes in a 2 x 2 under the ape and 0402's copper armour in the clothes' slots, as warm as leather: armour's own slots round
  the ape, little warmth (0479).

- 0239's diorama at 3 UI pixels a pixel, drawn on the frame thread and handed to the UI as rects: drawn on a worker at the window's
  pixels (0453).
- 0375: a log laid by the look, not the side clicked, and turned by the server from its copy of the player (no log could
  be stood up by it) [0381].
- Thirst and drinking (0145), drinking taking its water from the world (0246): no thirst, nothing drinks ([draft,
  2026-11-30] One need: hunger; nothing drinks).
- 0150's journal states and triggers (`noticed_by` noticing, `known_by` making known, a known entry noticing what it
  points at, notices "Journal: <question>" and "Journal: learned <title>", `/journal <entry> <state>`, the journal in
  the player's save and the state hash) and 0151's open questions, noticed pages and change marks: every entry is
  readable from the start [0302].
- A sleeping place does not skip the night (0047): a bed's `/sleep` does, by vote (0287).

- 0209's look worked out on each client alone, from the universe's seed and the player's name, never sent or
  saved: the server keeps and sends it (ADR 0212); the hash stays as the first look a name is given and as what a
  client falls back to. And 0209's other players known only by the roster once a second: those near come ten
  times a second.
- 0040's "hunger alone never kills while there is no food" (health stopped at 1 when starving): replaced by 0210,
  starving kills.

- 0036's playtest rows: the two eclipses from `nav::next_eclipse` (one sky cycle, Terra and Luna only) and the set-ups
  for light, the bars, death, flight and Luna: replaced by the sky's rows of ADR 0202, "Spectator mode, and the playtest
  menu rebuilt on the orbits' own times" (2026-11-24).

- 0007's radial gravity toward the nearest body's centre and a 9.81 gravity: replaced by 0024 (every body pulls, own
  orientation) and 0132 (G 19.62).
- 0007's collision by 45 sampled points and its "1.2 x 1.2 x 3.6 cells" box in 0.5 m blocks: replaced by grid-space
  collision (its own revision) and the 1 m blocks of ADR 0033 (the box is 0.6 x 0.6 x 1.8 m).
- 0007's snap over 1 m: replaced by numbered steps and eased corrections (ADR 0019).
- 0007's jump of 4.8 m/s: replaced by `phys::JUMP` 4.87 to 6.84 (0132).
- 0017's bare-hand 1 m cube dig (revised the same day to single blocks); its Q key for the shape (now B, ADR 0024); its
  H key for the hammer "until items exist" (items exist).
- 0023's `phys::FLY_MAX` 250 m/s and 1 km/s: replaced by 10,000 m/s (0073).
- 0023's font as "lowercase as small capitals": replaced by real small letters (0030).
- 0023's `/goto planet|moon`: replaced by `/goto` Terra, Luna, `home`, `spawn` (0036).
- 0023's outline turning once in 12 s: replaced by a turn every 3 s (0041).
- 0023's day of 1200 s in hunger/clock arithmetic: replaced by `sky::DAY` 1800 s (0041).
- 0040's "the inventory is kept" on respawn: replaced by piles at death (0047, 0148); its fuel-cell hunger icon and ten
  half-cell bars: replaced by the smooth bars and stomach (0040, same ADR, later section); its 3 m free landing at 7.7 m/s
  and 21 m/s kill: now 10.8 and 30 (0132); its save version 5 (now far older than the current version).
- 0040's hunger 1200 s per 20 points: now 1800 s (0041's day).
- 0041's Luna gravity "by the square-root rule" (0037) and the lamp radius 12 and 3/(1+d^2/4): the first replaced by
  radius-proportional gravity, the second changed since (code: `LAMP_R` 24.0).
- 0041's totality at 0.995 of Luna's size: replaced by 0.95.
- 0146's instant breath reset (0079): replaced by 2 s recovery (in 0146 itself).
