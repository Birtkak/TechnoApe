# Physics and destruction

What moves as a solid thing, how it breaks, and what an impact does to matter. Loose blocks falling cell by cell
stay in [mining-and-digging.md](mining-and-digging.md) - Loose blocks fall; this document is everything that moves
as a body.

## The developer's calls

### One rigid-body physics for everything that moves; impacts melt, boil and throw [0226, 2026-11-26]
The developer's call, asked before destructive physics and a meteorite playtest, with vehicles and spaceships to
come as multiblock structures:
- **One body model.** Every moving solid is a *body*: its own small block grid with an f64 pose (position,
  orientation), velocity and spin, mass, centre and inertia summed from its blocks' densities. It falls under every
  body's gravity (the same pull as the player's, `phys::pull`) and collides with the planet's grid and with other
  bodies. Ejecta, cut-off ground, vehicles and ships are all bodies; a body at rest on the ground may rejoin the grid.
- **Our own solver**, not a library: built on the grid like player physics, server-authoritative and deterministic
  from the seed. Its first version is a prototype that must pass a stack of 10 blocks, a 1000-block ship at rest,
  500 ejecta, a crash, and one hash on every run, with its ms per tick.
- **Bonds break by impulse and by load.** Each pair of touching blocks has a bond strength from its materials; hits
  break bonds by impulse, weight by load (an overhang too long snaps). What is cut off becomes its own body.
- **The planet's ground takes part.** Ground that loses its bond to the rest (by digging, impact or load) becomes a
  body, falls, and rejoins the grid at rest; this realises the collapse ADR 0079 designed.
- **The meteorite playtest** makes a crater of about 30 m from the impactor's mass and speed. Each material has its
  melt and boil points and heats (data, `data/blocks.toml`); what melts keeps its matter as a hot liquid that freezes
  back to that matter's solid (sand to glass); what boils goes into the gas cells (ADR 0191) as hot vapour that cools
  and falls back; loose and shattered blocks are thrown as bodies on arcs and land as a rim and blanket. Matter is
  counted: nothing vanishes.
Alternatives rejected: Rapier (a custom collider for the cube-sphere ground and a slower deterministic mode for
what our own solver gets by construction); bodies that only split when mined (a ship could never crash apart).
- **Players walk on and inside a moving body** in its own frame, as on the ground, while it flies or turns.
- **A body holds up to about 100k blocks** (a large ship or a station, some 50 x 50 x 40 m), kept in chunks, collided
  coarse to fine.
- **At rest, debris snaps and builds stay:** ejecta and broken ground at rest snap into the grid, each block to its
  nearest free cell, counted; a body built as a vehicle never rejoins the grid, it sleeps.
- **The meteorite is set off** from the F10 playtest menu (a fixed distance ahead, a countdown), by `/meteor [size]
  [speed] [angle]` at the crosshair, and headless by `run=impact`.
- **The order of the work:** the solver's prototype; bodies in the engine and on the wire; bonds; the meteorite;
  melts and vapour as matter.

### A meteorite is a body; one impact rule for every size, speed and target [0340, 2026-12-01]
The developer, on seeing the planet destroyer: meteorites should be real objects and all of it dynamic, since in play
anything of any size and speed can crash into anything; a 10 km asteroid keeps its worldwide effects by the same logic
as a small crash in space, so it is clear what will happen. Asked, they chose:
- **Literal sizes.** `/meteor 10000` is 10 km across; on our small planets that is planet-ending, and the rule must
  carry it there (the whole surface melted, the body disrupted) rather than scale it down. The planet destroyer row
  stays the dinosaurs' impactor at the body's size, as one case of the rule.
- **The land reshaped past the blocks.** A crater larger than block edits can carry (some 500 m) is written into the
  planet's land itself (its height map), its blocks generated from that; the dust, heat, gas and blast are never capped.
The plan, merged a stage at a time:
1. A meteoroid is a body flying by every body's gravity (ADR 0226, 0177), spawned on a real path (`/meteor` far out on
   one that meets the aim); it strikes whatever it meets: ground, a build, a body, a creature, a player, another moon.
2. One rule at the contact, from its mass, speed, angle and both materials: the shock pressure (impedance match) against
   the target's strength decides a bounce or rest (a thrown rock), a crushed pit, or a crater (Holsapple's scaling,
   strength to gravity regime in one law); vapour, melt, gas and ejecta as now; the blast and heat by its energy.
3. Its plume's speed decides how far the dust and vapour go: ballistic on that body, the whole sky past orbital speed.
4. The land reshaped for craters past the block limit; past the body's binding energy, its surface melted or the body
   broken.
Done first (2026-12-01): an impact's fireball and cloud are sized by its energy (`impact::energy`, `Event::Impact`'s
`joules`): the fireball's radius 66 m x kt^0.4 (Glasstone and Dolan), the cloud's top 3 km x kt^0.25 (a buoyant
plume), the meteor's head by its size; large particles draw as billows (`face = "puff"`). The destroyer on the 8 km
planet is some 455 kt: a 770 m fireball, a 14 km cloud.

### A meteoroid flies as a body [0343, 2026-12-01]
Stage 1 of 0340. A meteoroid (`impact::Meteoroid`: its place, velocity and size) flies each server tick by every
body's gravity (`World::gravity`), a leapfrog step (half a kick, the drift, half a kick), and strikes the first solid
cell the tick's path meets (`edit::aim` along it; not swept higher than 3 km over every sea): the ground, a build,
anything placed in its way after it was sent. Its strike is made from what it is then: its speed, its direction and how
steeply it meets the ground there. `/meteor` aims as before, but its path is real: flown backward from the strike it
asks for (the leapfrog run backward retraces itself) for its 5 s or 30 s, stopping early where further back would start
it in the ground (a slow rock was thrown), then forward as the ticks will fly it, which foresees the cell and tick it
strikes; a crater too wide for a tick is dug on a worker for that cell (0338). One that strikes elsewhere (something
built in its way) is dug when it strikes; a worker's dig whose meteoroid no longer flies is dropped; one that meets
nothing is gone a minute after its foreseen tick. On the wire `Event::Meteoroid` (at the end; `Meteor` is no longer
sent): the foreseen cell, where it is from there, its velocity, the seconds and its size; the client flies the same
path by gravity alone (`impact::flight`, a point a tick) and draws its head along it. Alternatives rejected: a rigid
body (ADR 0226) for it: its substeps hold a quarter block at 8 a tick, so at 20 km/s it would pass through the ground,
and a 13 m iron sphere is some 2,000 cells (a 10 km one cannot be one). Open: it does not yet strike rigid bodies,
creatures or players, nor bounce: the contact rule is stage 2.

### One contact rule: rest, pit or crater [0345, 2026-12-01]
Stage 2 of 0340. What a meteoroid meeting a cell makes follows from one law, Holsapple's pi-scaling of the crater's
volume with the strength and the gravity regimes in one sum (`impact::crater_m`; mu 0.55, nu 0.4, K1 0.2, K2 0.75,
Kr 1.1, the final crater 1.25 times the transient's 2 Kr V^(1/3)), from its size, its speed into the ground, gravity
and the cell's strength (`impact::strength`: shortcut, the block's hardness times 2 MPa: stone 15 MPa, dirt 1.5, sand
0.9). A crater no wider than the rock is none: it stays whole and goes on as a body of iron-nickel (ADR 0226) that the
solver bounces and lays at rest, snapped into the grid as a block to mine; one under `PIT_M` (3 m) crushes the cells
within its radius (shortcut: to nothing, not gravel) and the rock lodges, nearly stopped; a wider one is the crater of
0230/0338 with its blast, ejecta, heat, gas and dust. Small strikes are held by the ground's strength, so the playtest's
1.9 m at 1 km/s digs some 11 m in stone and 20 m in dirt (Collins's gravity law alone, used before, gave 30 m in any
ground); the destroyer's is held by gravity (some 470 m on stone, its strength all but beside the point). A 1 m rock at
5 m/s rests, at 30 m/s pits, at 1 km/s craters. `/meteor`'s speed now goes down to 1 m/s; a slow one's path is flown back
only to where it would have been rising, so it is a rock dropped from rest (at 5 m/s from some 0.6 m). Replaces:
Collins et al.'s eq. 21 for every crater (`diameter` is now the law on stone). Open: one set of constants for every
ground; a rigid body, a creature or a player in its path is not yet met (it meets the cells behind them); a body
bounces as the solver's soft contacts let it, not by the rock's own restitution. A rock met whole goes on at 40 m/s at most (`REST_V`: the solver holds a quarter block a substep), made in the open cell over the one it met; the pit and the rock are where it really met the ground, a crater at its foreseen cell when within 4 m. Open (review): a pit's crushed cells go to nothing without a door's other half or a chest's contents; the angle is reckoned against the body's up, not the face met (a rock flung into a cliff counts as grazing).

### Dust and vapour reach as far as the plume throws them [0346, 2026-12-01]
Stage 3 of 0340. An impact's dust and the steam the near gas does not take are lofted as far as its plume's speeds
throw them on that body (`impact::plume`), not 10 crater radii. The plume is split into 6 speeds from sqrt(g r) at the
rim of a crater of radius r (the gravity regime's slowest ejecta, Housen and Holsapple 2011) to half the speed into the
ground; the mass faster than v falls as v^(-3 mu) (mu 0.55, as the crater's law). Each speed flies ballistic at 45
degrees on the sphere: tan(theta/2) = (nu/2)/(1 - nu/2), nu = v²/(g R), the reach R theta along the ground (v²/g on
a slow throw, a quarter of the way round at orbital speed); past escape speed (nu >= 2) the whole body, evenly. So a
rock's dust stays near and a fast one's reaches km; the destroyer on the 4 km planet (escape some 390 m/s) puts some 6 %
of its dust over the whole sky and three quarters within some 600 m, the rest out to the far side. Shortcuts: what leaves
past escape speed all comes down over the whole body (a large impact's spherules did); no drag. Replaces: 0339's
10 crater radii (`LOFT_REACH`).

### Fast ejecta fly by gravity, round the body or off it [0350, 2026-12-01]
The developer: the destroyer should throw blocks into orbit, to come back down or go round. A thrown block's speed is
now also Housen and Holsapple's v = C1 sqrt(g R) (x/R)^(-1/mu) (C1 0.55, mu 0.55) from its launch distance x (from the
impactor's radius out), at most half the speed into the ground, where that is faster than the old landing 1.2 to 3
radii off. A thrown block faster than the rigid bodies' solver holds (`REST_V`, 40 m/s: a quarter block a substep) is a
body the solver does not step (`Server::flying`): it flies each tick by every body's gravity as a meteoroid does (0343),
its path swept for what it meets, and clients see it as any body. Where it meets something the contact rule (0345)
decides as for a meteorite of its matter 1 m across: it rests or lodges as a body of its own block, or makes a crater
of its own, its floor of its block, not iron (secondary craters); nothing said in chat. One gone 10 minutes has left.
On the 4 km planet the destroyer throws 160, all past 40 m/s, 23 past orbital speed (289 m/s), 19 past escape; 45 are
still flying when its crater has formed. A block's own crater lays all it digs (throws none: craters do not breed
craters) and its matter in its floor (`impact::dig_with`); it strikes as the iron sphere of its mass (0.86 m,
`block_size`); at most 4 meet the ground a tick (the rest wait a tick); a save loads its fast one-block bodies as
flying. Physics, not a choice: a block thrown from the ground cannot stay in orbit
(its path comes back through where it left), so one between orbital and escape speed goes far round the body and comes
down; past escape it leaves (Luna's pull may take it); one still flying after 10 minutes is gone (nothing comes round
for longer: Luna's pull might lift one into a lasting orbit, which this drops). Shortcuts: no drag; a save does not keep when one was thrown
(it flies its 10 minutes again). Also: the crater's chat counted its thrown blocks as 0 (a later
tick's empty list overwrote them).

### A crater past the blocks' limit reshapes the land [0351, 2026-12-02]
Stage 4a of 0340 (the developer: reshape the land past the block limit; the planet breaks into pieces past its
binding energy, stage 4b). A strike whose crater by the scaling law (0345, now uncapped: `impact::crater_full`) is wider
than the 500 m blocks can dig (`MAX_DIAMETER`) is not dug: it leaves a scar on its body's land (`world::Scar`), the
ground's height changed wherever it is made from then on: a paraboloid bowl a fifth as deep as wide (`DEPTH`), a rim
0.036 of the width high (Pike's simple craters), its blanket falling off as the cube of the distance out to 3 radii.
Heights, plant feet and water levels made before are dropped and the chunks within 3 radii meshed again; no river or lake
of the bake stands where the ground was lowered (the sea's own rule fills a bowl under sea level, a crater lake); heights
stay within the generator's bounds (AMP less 8 m). Every scar goes to every client (`ToClient::Scars`, all on join),
is saved (flagged by a bit in the bodies' `next`, after the loose stacks: an older save reads as before) and set again
on a body loaded later. The strike also kills within its lethal reach, throws 160 blocks from its bowl's ground at
Housen's speeds (0350: the fast ones fly by gravity) and lofts as dust the rock its shock vaporises (a half sphere out to
where it falls to rock's vapour pressure, the impactor too past iron's) by its plume (0346). `/meteor` sizes go to 100 km.
The developer: it carries heat and its own matter as a crater of blocks does (`impact::scar_heat`, reckoned from 2048
points over the bowl before it is reshaped, as `boil` and `dig` walk a small one's cells): the water there boils first
by its share of what the bowl held (steam to the near gas and the air grid), the rest of the heat melts rock, at most
the bowl, all of it poured as lava on the floor as a pool stands in the bowl (deepest in the middle, at most 10,000
columns, deeper where it is wider, the liquids spreading it; 300 columns a tick from the middle out, once its iron is
laid); each kind of block gives off its gas where the shock passes its
pressure (into the near gas and the body's air for good, its lime to the dust); the impactor's iron, unless vaporised,
lies in the floor as a half sphere of its volume (at most a million cells), laid over ticks as a crater's edits are.
Whoever stands within 3 radii is set on the new ground. On the 4 km planet 60 m of iron at 2.5 km/s makes a scar
757 m across and 151 m deep and pours 180,000 m3 of lava. The developer (2026-12-02): pour all of it, the lava to glow,
the scar on the map. A scar struck on land (its middle over the sea's level before it) is dry in all its bowl
(`Body::scar_dry`, decided once when it is made): the sea's rule does not fill it (it filled the bowl at once and
quenched the lava to basalt within 5 s), rain or a breach of its rim does; one struck in the sea is the sea's
(shortcut: a scar on a coast is all dry or all sea, its rim taken to hold the sea out). The client meshes the liquids'
tiles of a frame's messages once (a flowing pool's twenty a second, meshed one by one, held the frame for minutes). The map's globe draws each body's scars on its heights, a dry one as bare grey-brown
rock (`globe::Scars`). Shortcuts: the water it boils is taken from the open water's account, not from cells; a save made
while it pours keeps what was poured; a scar's blanket reaches at most
a quarter of the way round its body (larger ones are capped; past Q_RD* the body breaks, 0362); builds, edits and stored
water in a scar's bowl stay at their cells over the lowered ground; scars add (a second in a first's bowl deepens it). Review: a height tile, plant spot or water level made while a scar came is not
kept (the scars' epoch), the caches are freed outside their locks, a lazy body unloaded keeps its scars on its stub,
the re-meshing is not urgent, ejecta come from within 0.9 radii (past it the rim rose over them). Also: `acts=` keeps a
comma that starts no timed act in its act, so `1:say:/goto x,y,z` plays.

### A strike's melt is laid at rest [0390, 2026-12-07]

- **Decision** (the developer: "Yes settle crater lava"): a crater's melt is laid at once as the pool it ends as, one
  level, asleep (`Liquids::pour_pool`), instead of as a heap on the floor's middle that flowed for minutes. It fills the
  bowl from its lowest way out up until it holds the melt. Where that cannot be told (it would run past the crater's
  radius, or water is left in the bowl), or it would lie as a film under half a block deep (lava freezes before it has
  run that thin), it is poured and flows, as before.
- A reshaping strike's melt (0369) is still poured through some ticks, now over its pool's whole width, each column as
  deep as it ends (it was poured over the middle 10,000 and left to spread); after the last the pool is laid at rest
  (`settle_at`).
- Lava asleep no longer wakes for every unit that freezes, only once it or a neighbour has cause to flow: a pool that
  cooled was awake whole until it was rock.
- Every unit is in the ledger either way, and anything that disturbs the pool wakes it as it wakes a lake.
- **Shortcut:** two hollows with a sill between them fill to one level, not the nearer first.

### Water slows a rock, and ejecta far from everyone sink unseen [0396, 2026-12-08]
After a strike the sea and whole lakes kilometres off ran for a minute and more (the developer: "Yes, fix it"). The rock
it throws flew through water as through air and dug craters in the sea's floor.
- **A liquid slows a meteoroid** by form drag on a sphere of its mass (`Meteoroid::drag`): a thrown block loses a factor e
  of its speed in some 9 m of water, a 60 m meteorite in some 600 m.
- **Ejecta that come down in a liquid over 256 m from every player are gone** (`SINK_M`): no crater, no body, the water
  not touched. Nearer, they land as before.
- Alternative not taken: water far from every player not stepped at all (a dam or a mill would stop as its owner left).

### A reshaping strike pours at most 180,000 m3 of live lava and buries what lies loose near it [0369, 2026-12-03]
A scar's melt is poured as live lava up to `impact::LIVE_MELT` (180,000 m3, the pool whose cost was measured); the rest
is the scar's floor, its melt sheet taken as frozen at once (the chat still counts all of it, and what pours). Loose
stacks and debris bodies within its lethal reach (2 crater radii) are buried with the land it reshapes; builds and a player's death pile stay.
Both because a 1 km meteorite on the 8 km planet held the tick at 0.5 a second (bugs/2026-12-03_14-40-19): its 133
million m3 spread over the whole bowl, and 1,605 stacks left in the new rock were thrown out at up to 486 m/s.
Alternatives rejected: all the melt as hot rock under a thin pool (as many edits again as the lens); waking the stacks
and lifting each onto the new ground (a stack 700 m over a bowl still falls at once, all together).

### A break may part a moon from its planet [0372, 2026-12-05]
The developer, 2026-12-05: keep real physics. A strike that breaks Terra kicks what is left of her by the
impactor's momentum and the ejecta's recoil (489 m/s on the 8 km planet, 346 on the 4 km one), far past the
speed that keeps Luna bound (65 and 46 m/s), so Luna goes her own way round the sun; nothing holds her. (Real
too: a moon 60 radii out circles at a tenth of its planet's escape speed, and any strike that shatters the
planet kicks it by more.) Found by bugs/2026-12-05_04-31-22, whose 3,950 m/s was a misread turning rate
(fixed: `free::turn_rate`). Alternative rejected: a strike that keeps the momentum out of the remnant.

### A piece shines as bare rock [0371, 2026-12-05]
A piece of a broken body copied its parent's row, its colour too, so every piece of Terra shone as a point of
Terra's sea-and-air blue and a swarm of them read as a blue haze (bugs/2026-12-05_04-31-03, "too much blue
atmosphere"). A piece is airless rock: `Row::fragment` gives a piece of a body with air `PIECE_ROCK` (0.52, 0.49,
0.46, weathered granite and basalt), a piece of an airless body (Luna) its parent's own colour. Taken with it, a data
change (bugs/2026-12-05_04-29-10, "make meteor look better"): a meteor's head and trail are round billows
(`face = "puff"`, as the impact's fireball) instead of flat squares, the head a white-hot core in an orange sheath,
the trail glowing just behind it and cooling to smoke. Alternatives rejected: each piece's colour from its own
ground's blocks (a pass over its cell for a point a few pixels wide); dimming the pieces' points (they are real
sunlit rock, as bright as Luna's).

### A break makes 3 to 10 pieces [0370, 2026-12-05]
The developer, 2026-12-05: breaks were laggy; a planet or moon struck past its binding energy makes 3 to 10 pieces, so
there is less to calculate but it is still a show. `PER_BREAK` is 10 (was 256): the law's largest ten are kept and the
rest of its mass is the unresolved (back into the body by the speed law, or gone), as the pieces under `R_MIN` were.
`LEAST` (3): a break whose law has fewer pieces over 20 m still makes three, the room allowing. The destroyer on the
768 planet made 163 pieces, a strike just past the threshold 127; both make 10 now. Alternatives rejected: scaling the
ten pieces up to carry the mass the 256 held (the law's sizes no longer real); a setting (the developer asked for a
rule).

### A strike past binding energy breaks the body [0362, 2026-12-02]
Stage 4b of 0340 (the developer's calls, 2026-12-02: a strike past the body's binding energy breaks it; the biggest
piece stays Terra, same index and grid, lighter by `set_mass`; the pieces settle round each other by 0358's live
n-body; each carries its land as a cell of the parent, 0360; energy decides the count, capped by the 1024 bodies;
tilted land on shards accepted; real physics). The method is `reports/Planet break research.md` sections 1 and 2.
- **The law** (`impact::disruption`, Leinhardt and Stewart 2012): Q_R = mu V^2 / 2 / M_tot in the centre-of-mass
  frame; Q_RD* = 1.9 (3/5) G M_tot / R_C ((gamma + 1)^2 / (4 gamma))^0.852, R_C the radius of both masses at the
  target's density, G the world's (`big_g`); the body breaks when Q_R > Q_RD*; the largest remnant keeps
  1 - Q_R / (2 Q_RD*) of M_tot below 1.8 Q_RD*, 0.24 (Q_R / Q_RD*)^-1.5 past it. Head-on: the oblique strike's
  smaller interacting mass is not taken (shortcut). Hooked where a scar would be made (`meteor_scar`): a strike under
  Q_RD* still leaves a scar.
- **The destroyer row** (`impact::destroyer`): the dinosaurs' impactor at the body's size (6.7 m on the 4 km planet)
  was some 1e-12 of the energy that breaks Terra; it is now an iron 0.37 of the body's radius across at 49 times the
  home's escape speed from that radius (20 km/s on the 4 km planet), 60 degrees up: Q_R = 1.30 Q_RD* on every
  planet size (G goes as 1 / R), Terra keeps 35% as its remnant.
- **The pieces** (`World::plan_break`): the ejected mass M_tot - M_lr is split by N(>r) ~ r^-2.85, the second-largest
  piece 0.026 of it, down to `R_MIN` (20 m radius) or `PER_BREAK` (10 since 0370, at least 3) or the world's room. What is under the cut
  (the unresolved: on the 4 km planet's film 57% of M_tot, some 87% of the ejected mass) goes explicitly: the share slower than escape (by the
  speed law below, 63%) back into Terra's mass, the rest gone with its momentum. Pieces' mass + M_lr + returned +
  lost = M_tot (tested).
- **The cells**: a cap at the impact site of depth `Cell::for_fraction(R, M_lr / M_tot)` (constant density) is split
  by a power diagram (a weighted Voronoi split) fitted over 120,000 deterministic points of the cap in 8 rounds (seeds
  to their cells' middles, weights towards their masses); the unresolved mass has seeds too, whose cells are taken
  out but made no body. A piece's cell is the cap's plane and the bisector planes that bound it (found by clipping a
  polyhedron, at most 128), sharing one face warp (4 m, the break's seed); its mass and middle are its points'.
  Terra loses the one cap cell (the union of the cells, exactly, under the shared warp). A piece of fewer than 8
  points is unresolved.
- **The motion**: each piece leaves along the line from the remnant's middle through its own at v_esc (0.5 + an
  exponential tail of mean 0.5), plus the ground's turning where it was; its spin Terra's and up to 0.002 rad/s
  more; every velocity is then shifted by one so the impactor's momentum is kept; Terra recoils by that shift through
  its free state (`jolt`). Pieces of one break, and a piece and its parent, do not touch for `KIN_S` (30 s): their
  spheres overlap where they were cut. A body whose centre lies beyond a removed cap's plane meets that plane (the
  hole's floor), not its parent's sphere.
- **Planned on a worker, applied 3 s after the strike** (`BREAK_TICKS`, 60 ticks): the strike's flash and event go
  out at once; `World::break_job` reads the body's numbers for the break's tick (its turning is known ahead) and
  `BreakJob::plan` makes the plan on a thread of its own: the power diagram and each piece's reach (`Body::piece_reach`,
  its ground's farthest over 1024 directions), 0.4 to 1.1 s on the dev PC's cores for the 4 km planet's 147 to 169 pieces. At
  its tick the server takes the plan, waiting for the worker if it is late (said in the chat), so the break is the
  same whenever it finished and a replay breaks alike (tested: a run that waited and one that did not give the same
  bodies). One break at a time: a strike meanwhile digs its crater. A break planned in the tick held it 2.06 s.
  The worker has its own pool of half the cores (mesh jobs are not queued behind it); while a break comes the warp
  does not move the clock and `/time` waits, so it lands at the world time it was planned for. A worker that fails
  (no thread, a panic) digs the strike's crater instead, said in the chat.
- **Applied in one tick** (`World::shatter`, the server's and every client's, under a millisecond): the cap out of
  Terra, its mass and recoil, the pieces added in order as fragments (`Fragment::cut`: the cell, the transform from
  Terra's frame, the break's time and the reach) with their free states, all of it or nothing (every piece checked first). Before it the server fits the plan to the
world as it is then (`World::fit_break`): pieces past the room leave with the lost mass and momentum, and the names
follow the fragments made meanwhile (a `/fragment`). A piece's transform is a translation, so it
  starts where it lay and the land does not jump (tested to the micrometre). The animals in the cap are taken out
  (left, they fell through the hole and their sweeps grew each tick: one tick of 117 s). A player standing on a piece
  (in its cell and within its reach and 4 m: an outer cell is open outwards, so a spectator high over the body is on
  none) is handed to its frame (`World::ride`, `reframe`'s handover) with their motion over the ground kept, so they
  ride it, the client its own as the server does; a fragment keeps whoever is within its sphere (a neighbour's
  overlapping sphere does not take them).
- **A piece's grid** (`Body::of_cell`): its radius is its reach (the sphere it collides as) and its columns per face
  edge the power of two of chunks nearest that, so its chunks have coarser levels over them as any body's (blocks 0.7
  to 1.4 m across at its reach; 1 m layers there). Before, its columns were a whole number of chunks of no power of
  two, so every chunk was a root: 2,500 roots a piece, 420,000 slots walked for 169 pieces, a frame of some 3 s; now
  12 roots a piece, 3,160 in all. Roots wholly outside a piece's cell are not made (`Body::piece_misses`).
- **Moving pieces walk alone** (`Streamer::select`): when only bodies other than the camera's moved past their slack
  (or a fragment's job landed), those are walked and every other body's chunks are kept as the last walk drew them,
  unless one of those still asks for jobs; a full walk after 60 such. The slack is now measured from each body's
  centre (it was from the origin, so a body away from it, Luna, had some 100 km). A piece whose core is under 3
  degrees across hides nothing behind it (its horizon cone is skipped: 170 cones were most of a frame's cull).
- **Wire and saves**: `ToClient::Shatter` (the whole plan, a few kB) to everyone at the break; `ToClient::Removed`
  (every body's removed cells) right after a joining client's `Welcome`; `fits` checks bodies, plane counts and unit
  normals, every number finite and within reach and the room for the pieces. Saves v26 keep the cells after the free
  states and the fragments' cuts (with its parent's scar count at the break: a piece's ground has those scars and
  no later one, `Cut::scars`), and a break on its way (`breaking`: the ticks left and its plan, the worker waited
  for at the save); a 25 (the dev heat, 0361), a 24 and a 23 read their fragments' old layout (`Fragment24`).
- `/goto x,y,z h` stands h metres over that ground (to watch a body from space).
- **Cost**: in docs/perf-debt.md. Filmed: `out/break.gif` (`run=play save=0 planet=6144 seconds=80 warmup=36
  acts=...`, the destroyer's acts of docs/playing.md). The pale band of boxes in the first film was the destroyer
  itself coming in (1.6 km of iron and its trail), before the break, not stand-ins for pieces.
- Shortcuts: the break's heat, dust, gas and blast are not reckoned (only the flash event); rigid bodies, piles and
  edits in the cap stay where they were, its animals are taken out (not carried on the pieces); bound unresolved mass is not drawn (no debris ring: the
  research's ring inside the Roche limit); Terra's centre stays its grid's centre (the remnant's middle is off it)
  and it keeps its row's turning; a piece's spin axis is its parent's pole; contact is still spheres but for the
  hole's floor (a piece sinks into the kept ground beside the hole); a worker slower than 3 s (a PC busy compiling took 27 s) holds the tick until it is done; a fragment does not break again; a player at the hole's rim in a passing piece's
  sphere is handed to it.
Replaces: 0351's "a scar's blanket reaches at most a quarter of the way round its body (larger ones are capped until
the body breaks, stage 4b)" for strikes past Q_RD*; 0338's destroyer row; 0360's "left for 4b" but a fragment's edits
through its parent's store and collision against the cell.

## Bodies in the engine

### Rigid bodies on the planet's grid, on the wire and in the save [0227, 2026-11-26]
`engine::rigid` (the prototype's solver, prototypes/rigid-bodies) steps every body in the server's tick before the
falls, so debris snapped at rest wakes them; gravity is `World::gravity` at the body's centre. The planet's cells are
probed through `World::grid_at`: a cell's faces in grid units, turned into metres and normals by the grid's own axes
there (`Ground::axes`), columns past a face's edge folded, layers under 0 solid, solidity cached for a tick. A point
deep in rock escapes up its column. The planet's corners are probed against bodies of 27 blocks or more whose box
spans under 20,000 lattice points (shortcut: a coarse tree of the surface later). A block weighs 2600 kg until
blocks carry a density. A body's box holds at most 2^18 cells.
- **Debris at rest** (`Bodies::settle`): each block to the nearest open cell of the 27 round its middle (a column
  is 0.7 to 1 m, a body's block 1 m), else the first open one up to 8 layers over; a body with any block that finds
  no room stays a body (a build from then on). The edits are the tick's own.
- **Wire:** `ToClient::Rigid { full, poses, gone }`, last of the variants: bodies made since the last tick whole
  (all of them on a join), the poses (centre, quaternion as f64) of the bodies awake as the tick began, the ids
  gone. `net::fits` checks a body's cells fill its box with known blocks. Every server tick (20 Hz), which is
  three of the solver's 60 Hz steps (`Bodies::tick`; until 2026-12-07 one, so bodies fell at a third of the world's
  time), the client easing between two.
- **Save:** a tenth tail after the looks (`Save::rigid`, postcard `Bodies`); warm starts are not kept.
- **Client:** each block with a side that is not opaque is a particle cube, the debris look turned by the body's
  axis and angle (bit 14 of the info, `rigid::BODY_BIT`) with its block's whole texture; the pose is eased from the
  last tick's to this one's over a tick. Particles cast no shadow (shortcut: a body's own mesh when ships need it).
- **Command:** `/body <n 1-8> [block] [build]` drops an n-cube body n+2 m ahead and up.
Not yet: players stand on, are pushed by or walk in bodies (step 2b, ADR 0226's walking).

### Players stand on bodies, break and build on them [0235, 2026-11-26]
The developer's report (bugs/2026-11-26_14-51-04: fell through an 8-cube, could not break or build on it; like Noita's
cut trees, a thing to use before it settles). The bodies live in `World::rigid` (moved from the server), the client's
copy kept from `ToClient::Rigid` by `Bodies::news`, so the server's step and the client's prediction meet the same.
- **Standing:** `phys::blocked` counts a body's solid blocks (`in_a_body`: the box met at 3 x 3 points across,
  5 up, in the body's cells); a step begins by lifting a player a body moved into out of it along up, at most 4 m,
  to its surface within 4 mm. `open_ground` (spectator's landing) stands on a body too. A moving body carries the
  players standing on it and pushes those it moved into (`phys::carried`: each moved by the body's own motion at its
  feet that tick, its look turned with it, unless the ground is in the way). The server carries after its `You` of
  the tick, the client's prediction by the same rule when that tick's poses arrive, so the replay agrees. Bodies feel no player's weight (shortcut).
- **Aim:** `Bodies::aim` walks the ray through each body's grid; nearer than the planet's block, it takes the aim.
- **Wire:** `ToServer::Body { seq, id, at: [i32; 3], material }`, last of the variants: `AIR` breaks cell `at`, a
  block places it in an empty cell beside a solid one (the box grows, `Rigid::set_cell` keeps every other block where
  it is in the world), within `net::REACH`, never where a player's box is. Survival pays the block placed and takes the
  one broken as a dig would (loose, or the tool takes it; else nothing). The body wakes, is sent whole again
  (`Bodies::changed`), and goes when empty. A survival break is held for the block's dig time (`edit::block_time`):
  the first message begins it, one after the time breaks it. The aimed block is outlined (`hud::body_ghost`), red
  while held. Shortcuts: a tool wears no use on a body; a body broken in two stays one.
Amends: 0227's "Not yet" on standing (pushing and walking in moving bodies are still not done).

## The meteorite

### A meteorite digs its crater by the scaling law, throws and lays what it dug [0230, 2026-11-26]
`engine::impact::dig`: the final crater is 1.25 times the transient one of Collins, Melosh and Marcus (2005, eq. 21),
D_tc = 1.161 (7800/2600)^(1/3) L^0.78 v^0.44 g^-0.22 sin(angle)^(1/3), with g the world's pull at the point; at most
40 m (an 80 m one held the server 3.1 s and a frame 131 ms; 40 m holds it 0.44 s, frames under 10.1 ms). Its centre is the ground under what the strike met (it goes through a crown). The bowl is a paraboloid a fifth
as deep as wide; everything in it and over it to the crater's radius (at least 12 m) is cleared. The impactor's own
matter, a sphere of its size in iron-nickel (a block at least), takes the deepest cells by the axis. Of the ground
dug, 160 blocks picked evenly through the layers fly as one-block debris bodies from their cells, outward (and 0.3
downrange), 40 to 60 degrees up, landing 1.2 to 3 radii off, the farther the nearer the axis they were (Housen);
the rest is laid on the columns from the rim to 3 radii by (R/r)^3 in whole blocks (largest remainders), shallow
ground farthest (the overturned flap), never from the impactor's own cells. What stood over the ground in the bowl,
and on the blanket's columns, is flattened and lies under the ejecta; the ground is the generated surface, or the
first solid cell under it where that was dug. Counted: every block dug is thrown or laid. Deterministic from the seed and the
tick.
The playtest: `/meteor [ahead] [size speed angle]` (0.3-6 m, 100-20,000 m/s, 10-90 degrees; creative or a
spectator; 4 on their way at most) strikes the crosshair's cell or the ground 60 m ahead `METEOR_S` (5 s) later,
coming from beyond it towards the player. Default 1.9 m at 1000 m/s, 30 degrees up: about 30 m on Terra (30 degrees
so the fireball is in view of F10's row, which watches from 25 m up looking level). Wire: `Event::Meteor` (cell,
direction, speed, seconds, size) at the command and `Event::Impact` (cell, radius) at the strike, the last two
kinds; the client draws the fireball on its line each frame (`meteor fireball`, `meteor smoke`) and plays the
`impact` group (flash, spray, dust) and a boom. `run=impact` is a played run with F10's row a second in, 25 s.
Not yet: melt and vapour (ADR 0226's next step; a plant cell in the bowl is blown away uncounted), harm to players,
bonds. A pending meteorite is not saved.

### A meteorite's heat melts ground into its floor; what stands in its blast dies [0319, 2026-11-30]
The developer's reports (bugs/2026-11-30_19-04-25 "crater should be hot", 19-28-58 "deer survived meteor").
`engine::impact::melt`: 0.3 of the impactor's kinetic energy is left as heat in the ground (O'Keefe and Ahrens: a
third to a half), melting what that warms from 15 C to lava's pour heat and through its latent heat (lava's row of
`data/fluids.toml`, 2600 kg/m3): at least 1 m3, poured as counted lava (`World::splash`) in the floor over the hit,
after the column learns its new floor. The playtest default (1.9 m at 1 km/s) melts about 1 m3, which runs thin and is
gone in half a second; a real meteorite arrives at 11 km/s or more (12 km/s at 1 m: 19 m3, a pool of some 20 cells that
glows and heats the air over it, ADR 0257). Every creature within `impact::LETHAL` (2) crater radii of the strike is
killed by it, its meat and hide laid where it was, as a kill by hand.
Open: whether the playtest default becomes a real speed (the developer's taste: it was slow to be watched); harm to
players.

### A meteorite boils its bowl's water and shocks carbonates to CO2, into the air [0332, 2026-12-01]
The developer asked that meteorites vaporise water and put what they destroy in the air as CO2 or whatever gas comes
off the material; asked whether the heat budget or strict shock physics decides it, they chose both. The heat
(`impact::heat`, 0.3 of the kinetic energy, ADR 0319) is shared between the bowl's water and its rock by their share
of the bowl's cells: the water's part boils it (`impact::boil`, nearest the strike first, warmed from its pour heat
and through its `vaporise` heat, water's row of `data/fluids.toml`), booked as water's `vapour`; the rock's part melts
as before. The shock decides the rock: `impact::shock` is the peak pressure at contact by the planar impedance match
of iron on granite (Melosh 1989, linear shock speeds), along the strike's vertical speed, falling as (a/r)^2 past the
impactor's radius. A block whose row names `gas = [species, share, GPa]` (limestone and marble 0.44 CO2, dolomite
0.477, at 50 GPa, between calcite's incipient and complete loss) is gone where the shock passes that pressure, its
share of its 2600 kg let out as that gas at 1500 K in its cell (`Crater::gas`, `gassed`; dug = laid + thrown +
gassed). The playtest strike (1 km/s) shocks to about 4 GPa: it boils water but drives off no CO2; a 20 km/s
strike passes 50 GPa some three impactor radii out. The server lets all of it into the near gas (ADR 0254) at its
next step, and the steam of any fluid boiled off by lava or hot rock too (`World::take_boils` now gives its units;
before it was an effect only). On a body without air (Luna) it is gone.
Shortcuts: silicate rock is not vaporised (past ~100 GPa: no rock vapour species); a carbonate's lime is not kept;
one decay exponent (by speed since ADR 0338); the gas's heat one value. Water's heat share by cells, not by mass or by where the heat lies.

### The planet destroyer; wide craters dug on a worker and formed over ticks; rock and impactor vaporised to dust [0338, 2026-12-01]
The developer asked that the costs and limits be fixed, the small 60 m playtest meteorite dropped (the big one kept), and
a planet destroyer added: the impactor that ended most life on Earth at the same relative size or bigger, to test the
game's most extreme moments, with so much dust in the air that it reflects sunlight (that part is ADR 0339).
- **The destroyer** (`impact::destroyer(radius)`, `/meteor [ahead] destroyer`, F10's row 15, `run=impact destroyer=1`):
  10 km across against Earth's 6371 km radius, scaled to the body struck, of iron-nickel, at 20 km/s, 60 degrees up,
  seen coming for `DESTROYER_S` (30 s), watched from 1.5 km off its path and 600 m up. On the 4 km planet 6.7 m and a
  355 m crater (7.2 million edits), on the 8 km one 13.3 m and the largest crater, 500 m (some 23 million). `/meteor`'s own sizes stay 0.3-6 m.
- **Limits**: a crater is at most `MAX_DIAMETER` (500 m: the 8 km planet's 610 m was 42 million edits, dug in 26 s on its map, longer than its flight); the
  near gas takes at most `NEAR_KG` (500 kg) of each impact's steam and of its gas, nearest first (two tonnes of a
  lake's steam filled its 20,000 cells), the rest of the steam to the air grid with the dust (ADR 0339), all the CO2
  to the body's whole air (ADR 0335).
- **Costs**: what stands over the bowl and the blanket is walked up from the ground only until 4 open cells in a row
  (a crown over its trunk is reached, the empty sky is not: the 355 m dig 180 s -> 7.8 s); the columns are dug on every
  core (rayon, each column once), the sorts parallel with each cell's distance worked out once: the 610 m dig with its
  order 11.3 s on the play build on the noise land, but 98 s on the baked map, where every cell worked out its
  column again: its height tiles are built first (26 s; the rest is the cells' tile lookups, each under the cache's lock). A crater over `ONE_TICK` (40 m)
  is dug on a worker from `World::view_near` (the ground within twice its width) while the meteorite comes in; the
  strike waits for it on its own tick (it is done well before). Its edits are then applied `FORM_EDITS` (15,000) a tick, a column at a time from its top down, the
  bowl from its middle out, then the blanket from the rim out, its ejecta thrown once the bowl is open; when all are in,
  its heat, gas, steam and melt (`formed`); its dust goes up as it strikes. The 500 m crater would form over some 80 s at 50 to 60 ms a tick (its edits' water gaps, ice and cooling; the
  loose blocks' wake and the hanging blocks' check are not run for them: 0.45 s a tick of 60,000; by the cells' own distance
  each tick touched a shell of thousands of columns, regapped every tick: 1.3 s).
- **Vaporised**: the shock's decay exponent is by the impact speed (Pierazzo et al. 1997: n = -1.84 + 2.61 log10 v
  km/s, 1.5 to 3); rock past 100 GPa is vaporised (`Crater::vaporised`), and the impactor itself past 200 GPa (none
  of it laid in the floor); both, and a carbonate's lime, are dust (`Crater::dust`, kg), lofted with the steam the near
  gas does not take into Terra's air grid as far as its plume throws them (0346); on other bodies it is gone.
  Counted: dug = laid + thrown + gassed + vaporised.
- The boil scans only the columns with water, stored or generated (the bowl's cells were 6.3 ms of the playtest's strike).
- The small row (60 m ahead, from 25 m up) is gone; `run=impact` is the big meteorite at 4 s for 30 s, the destroyer's
  130 s (strike at 34 s, formed by about 115 s).
Open: the clients take each forming tick's 15,000 edits as they come (not measured apart); the dust's look is 0339's;
a pending meteorite and a forming crater are not saved.
Review (2026-12-01): a worker's dig is named by its cell and its strike tick (two meteorites on one cell took each
other's); the strike waits for it on its own tick, so a replay strikes on the same tick (a dig later than its 30 s
flight stalls that tick, said in chat); a dig that panics is a meteorite burnt up, said in chat, not a server down;
the worker digs on a rayon pool of its own, two cores left for the air, tiles and meshing; walking down, a cell above
`clear` or outside the rim is passed, not an end (a cliff's foot in the bowl was left as a pillar). Still open: the
edits come from a copy of the ground at the command and are written over what was changed in the 30 s after (a
creative tool); a forming crater and the dust not yet laid are lost in a save; 15,000 edits a tick are some 300 KB a
tick to each client; loose blocks on a crater's walls do not slide (shortcut). Filmed (2026-12-01, the 8 km planet's
spawn, a coastal strike): once the sea floods the bowl and the blanket's thin columns come, a tick of 15,000 edits
takes 0.2 to 1 s (water's regap, its steps and its cooling: some 47 us an edit), so the 500 m crater forms over
many minutes; the perf-debt row has the ideas.

## Lava bombs

### An eruption throws lava bombs as bodies that cool to scoria [0243, 2026-11-26]
The developer (F9 2026-11-26_14-53-31): "maybe with our new bodies system eruptions can be cooler". Each second a
crater's conduit is open (while the home is loaded), `World::bombs` throws `BOMBS` (4) blobs of melt, none while
`MAX_BOMBS` (24) hot ones fly: each a one-block debris body of the new block `lava bomb` (id 62, glowing, `light`;
dug out of the air it drops scoria), 2 m over the first open cell over its lake's middle (`World::bomb_from`), up at
25..45 m/s within 34 degrees of the crater's up, each a step further out its own way (bodies started in each other cost 61 ms a tick to part), tumbling, picked from the server's seed and the world's clock. They
fly by `World::gravity` and collide as any body. After the bodies' step the server (`bombs_step`) turns a bomb's
cells to `scoria` (id 63, the frothy rock) once it is `BOMB_COOL_M` (70 m, some 6 s of flight) from the nearest
launch point: from then on it is ordinary debris, laid in the grid at rest. One that comes to rest still hot nearer
is gone into a splash of its cubic metre of melt (`World::splash`: counted lava at its cell, in
`Liquids::erupted`), which runs and freezes to basalt by the liquids' rules; with no room for it, it cools there.
Cooled by distance, not age, so a bomb needs no state of its own and a loaded save throws and cools the same. The
client draws a hot bomb's glow and smoke trail with the `lava bomb` group of `data/effects.toml`, following its body
until it cools or is gone. Wire and save: nothing new (a body, its cells told again once as it cools). Not yet:
bombs that break apart, the melt taken from the chamber, fire on what a hot one lands on, harm to players.

## Fire

### Fire spreads [ADR 0286, 2026-11-28]
The developer (2026-11-28): fire that spreads, "lava setting a tree ablaze"; simple and readable but real, things
burn because they burn, no Vintage Story depth. A block row that burns has `burns` (seconds alight) and `catches`
(the chance a second a burning neighbour lights it): logs 75 s / 0.05 and leave `ash` (id 271, loose, falls),
leaves 10 s / 0.3, shrub and reed 6 s / 0.4, bamboo 40 s / 0.08, planks, the workbench, chest, chair, table and
doors 50 s / 0.08. Soil (grass blocks too), stone, sand, water and metal do not burn. A burning cell is the new
block `fire` (id 270: solid, cutout, light 1.6/0.8/0.3, `radiates` 800 C to the felt temperature's rays); the server
(`engine::fire::Fires`) keeps each one's fuel and the tick it burns out (its time a quarter either way), in a
`BTreeMap` by cell. Each burning cell is stepped once a second on its own tick: burnt out it is its fuel's ash or
air; water in a cell beside or over it, or rain open to the sky (no opaque block in the 32 over it; a chance of
rain mm/h / 40 a second, the live air's rain), puts it out and gives the fuel back; otherwise each neighbour that
burns catches by its `catches` times 3 upwards, 0.3 downwards, and sideways 1 + 0.15 per m/s of wind along the way
(at least 0.25). What sets it going: lava (the surfaces near players the gas already finds, ADR 0257) beside or under
a cell, 10 times its `catches` a second; a burning open fire (a campfire) the cell right over it only, 0.05 times
(leaves hung over it in about a minute, a wall beside it never); the bow drill struck on a block that burns, as on
a furnace (ADR 0283: a tinder from the pack used, the drill worn a use but in creative). Every chance is a hash of
the seed, the tick and the cell; at most `CAP` (2048) burn, a new cell catching only as one goes out. A cell put
out by water or rain cannot catch for 10 s; a cell a player stands in never catches (a fire is solid); a door's
half catches with its other half. A fire is a flame: no tool takes it whole, so digging it puts it out and gives
nothing; one placed by hand (creative) or found in a loaded save burns 30 s more, to air, and one over the cap
goes out. Feet in or on a fire lose a point every 0.3 s (lava's 0.1 s). The client draws the fire's flames and
smoke on the 16 burning cells nearest the camera within 64 m, chosen once a second; the rest glow by their light.
Wire and save: nothing new, a burning cell is an edit; a save keeps the fire blocks but not their fuel.
Alternatives rejected: a burning flag on the cell (no room in the edits, a new wire and save field); one fire
block per fuel (the fuel kept beside it is enough); scanning for flammable blocks near heat (only burning cells are
stepped). Not yet: lightning that strikes the ground (the client's is a picture only), a lava bomb that lands hot
lighting what it hits (its splash is lava, which does), smoke as a gas, charred blocks.

### No fire without oxygen [ADR 0311, 2026-11-30]
bugs/2026-11-29_15-25-59 (a fire lit where there is no air). A fire breathes the near gas (ADR 0254), not a rule of
its own: a burning cell draws on the air of its own cell and the six beside it, and burns while the most oxygen in
them is at least 14 % by moles (`fire::MIN_O2`, wood's limiting oxygen; Terra's air holds 21 %, Mars's 0.2 %, Luna
none). Under it a fire goes out as water puts it out (its fuel left, damp 10 s), a cell does not catch, lava and a
campfire light nothing, and the bow drill lights nothing (its tinder kept). Each second a burning cell takes the
oxygen its heat burns out of its open cells beside it, by Thornton's rule (13.1 MJ a kg of oxygen whatever burns) at
0.5 MW a cell (`fire::HRR`: its flaming faces', not its whole mass over the game's minute-long burn), so a stone
pocket's air is breathed down and its fire goes out within seconds, while in the open the air at rest flows back in.
Leaves and plants let the air through (solid but not opaque: read as the air at rest), so a crown's fire is not
choked; another fire is not air. Spread in the open is unchanged. Not yet: the oxygen turned into CO2, smoke and heat
in the near gas (docs/design/reactive-world.md, stage 3); a porous cell's own store (a room packed with leaves never
runs out); a flue's draught (a 1 m shaft over a fire chokes it, the near gas has no buoyant flow).

### A fire is flames on the block that burns [ADR 0312, 2026-11-30]
bugs/2026-11-29_15-09-43 and 15-09-54, the developer: "make fire more real instead of being a weird leaf looking
block", "an entity that sits on top of the block and around". A burning cell keeps its block: a log alight is a log,
its flames on it. What burns lives only in the server's `fire::Fires` (the fuel and till when) and in
`World::fires` beside the furnaces' fires; what catches and goes out is told as a furnace's fire is
(`ToClient::Fires`, and the list to a joining player), so the wire and the save have nothing new. Burnt out the cell
is its ash or air (the one edit); put out by water, rain or want of air it is simply out, the block untouched; dug or
built over it stops. A client glows a burning cell with the fire block's light while it burns and plays the effect
group `burning` on the cell itself: flames off its faces (`start = "faces"`) and over its top, embers and smoke, on
the 16 burning cells nearest the camera (the rest glow). The felt temperature's rays see a burning cell's flame at
the fire's 800 C, the near gas is warmed over it (ADR 0303), feet on it burn. The `fire` block stays for a fire placed
by hand (creative) and a save's fires from before, which burn 30 s to air as before. Not saved: a save loaded holds
its fires out, their fuel left (a fire block of a save from before burns on). Alternatives rejected: a burning flag
in the edits (new wire and save fields), a model per burning block (a model is a block's own look, not laid over
another's). The air the near gas warms over a fire, lava or a furnace (ADR 0303) is now the server's own
`World::warm_air` too, so every server reader of the air takes it, not only the felt temperature: a crop beside a
campfire grows or dies by that warm air (the review, 2026-11-30: said here on purpose, one physics).

### The campfire is walked into and burns the feet in it [0318, 2026-11-30]
The developer's call (bugs/2026-11-30_19-47-34): the campfire is not solid (collision is whole cells, and a fire a
few hands high is not stood on); it is aimed at, used and dug as before. A lit open fire burns the feet in or on it as
a cell of spreading fire does (a point every 0.3 s, `vitals::FIRE_BURN`); a closed furnace does not. A block not
solid may name a tool and a window when it has a hardness, and digs in its time (an open door: hardness 2, axe, as
the shut one). Its light: the campfire state's strength 2.0 (was 0.9). A cell alight reads its flame's heat on the
look-at panel (800 C, an open fire its furnace's top), not the air's (bugs/2026-11-30_19-02-41, 19-44-53).
Water in an open fire's cell puts it out, its embers cold (`Furnace::douse`), so it needs a spark again.

## No longer holds

- ADR 0362's up to 256 pieces a break: 3 to 10 since 0370.
- ADR 0338's destroyer row as the dinosaurs' impactor at the body's size (6.7 m on the 4 km planet, a 355 m
  crater): it breaks the planet since 0362.
- ADR 0286's "a burning cell is the new block `fire`" (and its client effect on the floor of the cell over it): a
  burning cell keeps its block, above.
