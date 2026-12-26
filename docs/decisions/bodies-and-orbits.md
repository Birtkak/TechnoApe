# Bodies and orbits

Terra, Luna and any other body as rows of `data/bodies.toml`: parents, poses, the sky's clock, tilt and seasons,
eclipses and the moon's look, and the magnetic field. What holds today. Numbers in brackets are the ADRs
(`archive/NNNN-*.md`) a decision came from; INDEX.md lists every number.

## The developer's calls

- **Luna is a fixed part of Terra**: always 3.7 times smaller, 30 Terra diameters away centre to centre, as the Moon to
  the Earth, so a total eclipse on Terra is a perfect one; dynamic with the planet's size (2026-11-11). [0041,
  amending 0027]
- **Totality is widened** to some 115 m across, a few seconds at any spot (the sun is 0.95 of Luna's size seen from
  under her at new moon). [0041]
- **Luna's orbit leans 2 degrees** (chosen from a table of tilts and how often eclipses come); "common eclipses too
  cuz they are cool"; Luna's day of one month (8 Terra days of sun, 8 of night, 16 to the month): "perfect". [0037,
  0041]
- **A 30 minute day** (`sky::DAY` = 1800 s). [0041]
- **Seasons from an axial tilt** were chosen as a live system of the world (2026-11-10). [0026] The tilt is 25 degrees,
  raised from 20 on the developer's trial. [0055, 0060]
- **No tides** (2026-12-21): the sea stands still. [0540]
- **Real gravity stays as built** (2026-12-21): all four choices of 0181 kept. [0540]
- **Keep the orbit, glow the night:** an empty moonless sky is not a bug; a faint blue night glow in air instead.
  [0041]
- **The stars are fixed in space and turn as the body turns**: "keep it true". [0041]
- **Seasons stay close to realism** (the seasons reach the whole air). [0060]
- **Open taste calls:** the tilt (`TILT`, 25 degrees; 23.4 is the Earth's), and the season's strength (`SEASON_K`). [0055, 0060]
- **Bodies are data, any number of them**, a body posed on its parent, the GPU's four bodies a stated limit
  (planet-model.md's order of steps). [0163]
- **The magnetic field is a value of the world** and its first effect is the aurora; draining the core must change the
  sky. [0164]

## The bodies

- A body is a row of `data/bodies.toml`; a row's place is its index, on the wire, in saves and in every frame; never
  reorder rows. Row keys of 0163:
  - `parent`: `"sun"` or the name of a row **above** it (a pose is worked out down the rows, never round a loop).
  - `home = true`: the home world, whose are the spawn, the ore and its ledger, the weather and the herds.
    Exactly one row, and it must be the **first** (checked): every frame index 0 stays the home's. It circles the
    sun and has a moon (`bodies::moon`, its first moon, which sizes the sun and is the one the sky's eclipses,
    and moonlight are of).
  - `bake`: `"terra"` (ADR 0043) or `"luna"` (ADR 0070); none: the seed's noise alone. [0163] (the row later carries
    `stages` in place of `bake`, 0165)
  - `orbit` is in the **parent's** radii (Luna's parent is Terra, so her 60 stands) and never nearer than
    `orbit_min` metres; a body that circles the sun and is not home has `size` and `sun` (its distance in its own
    radii) and no `orbit`.
  - Terra: `parent = "sun"`, `home = true`, `sun = 23500.0` (1 AU in Earth radii); Luna: `parent = "Terra"`,
    `size = 3.7`, `orbit = 60.0`. [0041, 0163]
- **The sun's size** is derived in `Sky::new`: seen from the ground right under Luna at a new moon it is
  `SUN_UNDER_MOON` = 0.95 of Luna's size. On the 4 km Terra: Luna 1150 m in radius, 255 km out; the sun some 435 km in
  radius, 99.7 Mm out. `Sky::new` asserts the moon clears the planet's ground. [0041]
- **Where grids lie:** body i's grid lies at `i * MOON_AT` in the shared coordinates (`MOON_AT` = 10,000 km on the x
  axis; the inertial origin is -10^10 m), so no body's frame (1.5 x its sphere of influence) reaches another's at any
  size. [0041, 0163]
- **World:** `World::of(rows, [(columns, map)], seed, warp, gen)` builds any rows; `with_grid(planet_n, moon_n, ..)`
  stays for tests and the command line (the home gets `planet_n`, its first moon `moon_n`, any other body its row's
  `size`, `bodies::sizes`). `World::moon` is the sky's moon; the client's moonlight index, the HUD and `bench`
  `look=<body>` use it or the row's name. `planet=` and `moon=` are unchanged. [0163]
- **Poses** (`World::pose`, `sky.rs`): the inertial frame stays centred on the **sun** (`Sky::sun` is the origin, the
  home circles it, `Sky::round_sun` places other bodies); the home's grid is at the origin of the shared coordinates.
  The home is posed by the sky (`Sky::planet`). A moon is on `Sky::circle` around its parent's pose at `orbit` parent
  radii, face to the parent (tidally locked), once a month by Kepler's law against the home's first moon for a
  parent as dense (`(q / q_luna)^1.5`, q the orbit in parent radii), rounded to a whole fraction of the sky's
  `PERIOD` (`sky::period`) so the sky still repeats. `Sky::moon` is `circle(planet, moon_orbit, MONTH)`; Luna's
  period comes out `MONTH` exactly (PERIOD / 27), so Terra and Luna pose to the bit as before. [0163]
- **A body that circles the sun and is not home** (`Sky::round_sun`): a circle in the ecliptic at its distance,
  starting where the home starts, once a year by Kepler's law against the home's (rounded to a fraction of `PERIOD`),
  not turning (identity rotation, spin 0). A stand-in for real orbits. Its sphere of influence is the home's; a
  moon's is a quarter of its orbit (Luna's as before). [0163]
- **The GPU's limit:** `engine::bodies::MAX` = 4 (a world of more is refused by `World::of`; `World::gravity` keeps
  its centres in an array of that size); `gpu::MAX_BODIES` stays 4 (shaders mask a body id with `& 3u`). The client
  refuses to start with a message when `data/bodies.toml` has more rows (`gpu::bodies_fit`). The sky shader's
  nearest body looks at all four slots (an unused slot has radius 0). A fifth body needs the GPU's body slots and the
  id bits in the quads widened first. [0163]
- **Formats** (a list instead of two named bodies; every older world keeps generating and replaying bit for bit):
  - Save **version 22**: `Save { bodies: Vec<(i32, Option<u64>)>, .. }` (columns and map hash per row) in place of
    `planet_n, moon_n, map, luna`. A 21 or older is refused (0535). A world whose save lists another number of bodies than the
    rows is refused (`Server::on_map`). [0163]
  - Welcome: `ToClient::Welcome { id, seed, bodies, blocks, items, gen }`; the client, the bot and the title screen's
    download fetch every body's map by its row's bake. No wire version: client and server are one build. A client
    given another number of bodies than its rows refuses with "the server has N bodies, this game M: update the game"
    (`bodies::known_bodies`). [0163]
  - Recordings: `Ev::Start { bodies, seed, dt }` and `Ev::Loaded(Save)` are new variants at the end; the old ones keep
    their places as the empty `Start21` and `Loaded21`; a recording of theirs is refused. [0163, 0535]
- **Locks:** `made_hash` for seed 1 planet 6144 (`mantle=0` 0926f028ddcd85a7, `gen=1` 37b2d1b1006b66f7, `gen=2`
  a2ef250b3ed4203a, default bfb878ce14d32b75) and the `record_tests` bit lock hold; Terra and Luna pose as the sky
  does (`terra_and_luna_pose_as_the_sky_does`). [0163]
- **Open:** real orbits (planet-model.md "Orbits are real"): the sun-parent pose and the Kepler rounding are
  stand-ins; the home must stay the first row (lifting it means every `bodies[0]` of the home's systems); eclipses,
  and moonlight count only the home's first moon; the globe overlay and the waypoint colours know Terra and
  Luna by name; a world made before keeps its bodies, so a new body needs a generation number. [0163]

### Mars is a body in the world [0173, 2026-11-19]
A new universe (world generation 5) has three bodies: Terra, Luna and Mars round the sun; worlds made before keep
two, bit for bit. Mars's row moved from `data/drafts/bodies-mars.toml` (deleted) to the end of `data/bodies.toml`.
- **The `since` rule:** a row may state `since = k` (default 0), the first generation it is in; `bodies::parse`
  refuses a home with `since > 0` and a row older than the one above, so a generation's bodies are always the first
  rows (`bodies::of(gen)`). Mars has `since = 5`; `world::GENERATION` is 5 (`known_generation` takes 5, refuses 6).
  Every place that turns rows into bodies takes the world's generation: `World::with_grid` (and so `baked`,
  `report=1`, sys), `Server::on_map` (a save's body count against its generation's rows, not all rows: a two-body
  version-22 save of generation 4 loads, `tests/fixtures/v22-gen4.sav`), the client's and bot's welcome
  (`known_bodies(n, gen)` after `known_generation`: another count is "update the game"), the soak's bots; saves and
  `Ev::Start` already carry the list (0163). The title menu's "Making the universe" bakes the rows of the new
  world's generation (`menu::world_bakes`: a `gen=4` world bakes no Mars) and shows Mars's stages ("the planet's
  craters", ...) in its bar. A save whose list is empty or short is refused with its count, not an index panic.
- **Its map in a world:** `with_grid` bakes any body after the home's moon by its row's bake when the home is on a map;
  `Body::with_map` takes a Mars map with no sea and **no caves** (its marked tubes wait for its rock).
  `bake::find` finds a kept Mars map by hash (`mars::find`, by its row's file name), and a map fetched from a server
  is kept under that name (`mars::keep_any`; shortcut: the one planet's row); the server's map hashes in the
  welcome include Mars's. `Map::crust()` (Luna's or Mars's: no sea); the height clamp is `AMP` on a Mars map (its
  352 m summit); river and lake water only on Terra maps of version 4 to 7 (`Map::holds_water`: Mars's beds are cut
  but dry). `Body::rock_body` is Mars's own row on its map.
- **Ground per kind** (`data/biomes.toml`, rows 22..=32 after Luna's; top, band to 4 m, rock below), so that the
  real planet's contrast of bright dust and dark basalt reads from orbit: cratered highland red dust / mars regolith
  / breccia; dust plain red dust / mars regolith / basalt; lava plain basalt sand / basalt / basalt; basalt shield
  basalt sand / mars regolith / basalt (dark as the low shield Syrtis Major; the real tall Tharsis shields are
  dusty, a simplification); canyon floor mars regolith / gypsum / basalt; chaos mars regolith / breccia / basalt;
  outflow channel mars regolith / mars regolith / basalt; sediment basin clay / gypsum / gypsum and delta clay /
  clay / sandstone (light-toned); polar ice ice / dusty ice / basalt; frost frost / mars regolith / breccia. No
  plants, clutter, patches or snow on any.
- **New blocks** (end of `data/blocks.toml`, colours and patterns from the rows, no paintings): 222 red dust (the
  iron-oxide dust: iron and pigment), 223 mars regolith (broken basalt and dust: sintered bricks), 224 breccia
  (rubble 197; the impact-welded old crust: building stone), 225 gypsum (rubble 198; the dried lakes' sulfate:
  plaster, water when heated), 226 dusty ice (the caps' layered ice: water when melted and filtered), 227 frost
  (carbon dioxide frost: carbon dioxide), 228 basalt sand (the dark windblown grains of the young lava: casting and
  glass sand). No recipes. Rubble 199 is the last of 160..199. (Ids past 255 are allowed
  since 0170.)
- **From its row:** its interior (gravity 8.40 m/s^2 against Terra's 19.62, 0.43; field 0.0000: no aurora), no air,
  no sea; its pose is 0163's sun ring at 1.5 AU (year 1.84 of Terra's). **Still Terra's or none:** it does not spin
  (0163's identity rotation: its day is its year, the sun crosses its sky once in 1.84 Terra years); weather,
  clouds, aurora, seasons, plants and herds are the home's (body 0's frame) and none reach it; the sun's
  light is one strength everywhere (its disc is drawn smaller from Mars by distance alone); the globe overlay (M)
  keeps Terra and Luna only (its seen masks are two in its file and GPU buffer); `MOON_AT * 2` places its grid.
- **Left** (each its own run): rock provinces under its ground stack (`rocks.toml` rows with `body = "Mars"`, so
  the band's 4 m is not the whole column's change: the caps are 4 m of ice over basalt); ore (iron oxides,
  sulfates, clays, ice) by those provinces; caves and lava tubes from its 11 marked tubes (`caves.toml`'s round
  tubes in its shield basalt); thin air (about 0.01 atm), its butterscotch sky and dust; real orbits and travel
  time; Luna's row stopgaps (`weight_g`, Terra's densities); a minimum size for a far body seen as a point (from
  Terra Mars is far under a pixel, and Terra from Mars).
- **Locks:** Mars's map seed 1 n 832 552a1c34492c457f, n 3328 8703842819e918b5 (as `bakemap=` made them before);
  Mars's generated blocks at generation 5 (`mars_generates_as_locked`) 3b6b6a314af6caa5; `made_hash` unchanged
  for every generation, Luna's c6a367341bda1227 / cdd810732c670a46 and her blocks b0f00158257f21d2 at 4 and 5.
- **Costs** (play build, seed 1, 4 km planet; `docs/perf-debt.md`): Mars's bake 3.1 s once; the world with its map
  kept 1.7 s against 1.5 s with two bodies; standing on Mars RAM 1.8-2.1 GB, VRAM 1.08 GB; on Terra VRAM 1.34 GB.

### A gas giant's air is real, all the way down (ADR 0629, 2026-12-23)
The developer's call: "also make jupiter a real atmosphere now too". Every number and rule under it is Claude's, to be judged in play.
- **A row's `[body.deep]`** (engine `deep.rs`; any gas body's, so Saturn, Uranus and Neptune need numbers only): pressure and heat
  at the cloud tops, the gas's molar mass and heat capacity, winds by latitude, gusts, a storm, decks of cloud. Worked out from the
  depth alone, never simulated: it holds no cells and costs nothing where nobody is. No save, protocol or generation change; it is
  in every world that has the body.
- **Jupiter's numbers** are the Galileo probe's: 1 bar and -108 C at the cloud tops, the heat rising as gas pressed together does.
  Heights are squeezed 32 times (`SQUEEZE`), as the planet is small: 3 bar 500 m down, 22 bar and 161 C at 2,000 m, 183 bar and 564 C
  at 5,000 m. The floor is where the gas is pressed to metal, 9.3 km down. Over the tops it thins out to nothing at 1,500 m.
- **Its winds** are Cassini's bands, up to 150 m/s east or 60 west, on top of the planet's own turn; the storm swirls at 120 m/s;
  gusts to 14. A player falls and drifts in the air that moves, so hanging in it is quiet and it carries them round the planet.
- **It kills by what it is**, by the rules every air has: no oxygen (`Harm::NoO2`, said as such, on Venus too), then the pressure
  and the heat. Bare some 20 s, a space suit to 25 bar (two minutes' fall), a hard suit to 130 bar.
- **Ships** fly against the moving air and go as deep as a hull holds, 10 bar (`HULL_PA`), some 1.2 km: deeper they do not sink, rather
  than break, so a careless dive is no lost ship. A ship too weak for the planet's pull is told so. Those that never land stay over the air.
- **Dropped things** and a dead player's pile sink and are gone 400 m down (`LOST_M`), and the player is told.
- **Its look** (`deep.wgsl`, `deep=0` compares): three decks in heaps with gaps, ammonia ice, brown ammonium hydrosulphide, and water with
  lightning and thunder; the clear gas in the row's own `hue` (brown on Jupiter and Saturn, blue-green on Uranus,
  deep blue on Neptune, 2026-12-24); from some 350 C the gas glows itself. The top deck wears the band's colour it is in.
- **Not built:** anything to harvest or to stand on in the clouds. (Its floor and what is under the clouds: the next entry.)

### Under the clouds of a gas planet lie seas without a surface, rain, metal and black ice (ADR 0672, 2026-12-24)
The developer's call: "make atmospheric layers and liquid/solid states deeper down trough pressure like irl be there and look mighty pretty. half the
fun of this game will be exploring new worlds and enjoying the alien looks". Every layer, number and look is Claude's, to be judged in play.
- **`[[body.deep.layer]]` and `[body.deep.bed]`** (engine `deep.rs`): up to three layers under the decks and what nothing sinks through under
  them, each with its depth, pressure, heat, density, how far one sees, its colours and a sentence for the player. From where the first comes on,
  pressure, heat and density go evenly (in their logarithm) from one to the next, so there is no surface anywhere, as there is none in truth: past its
  critical point a gas thickens to a liquid. Above it nothing changes: suits and ships hold as deep as before.
- **Jupiter and Saturn:** liquid hydrogen, helium rain, metallic hydrogen, a core of rock and ice dissolving in it. **Uranus and Neptune:** hot
  water with ammonia, diamond rain, and hot black (superionic) ice, which is solid ground. Pressures and heat are of the size models have (Juno for
  Jupiter; Saturn's rain is thought to give much of its heat; black ice was made in a laboratory in 2019). Unsure in truth: whether the diamonds fall
  as such, how deep the rain goes, and all of how it looks, as nobody has seen it: chosen for looks. The depths are squeezed far more than the air's.
- **The jets end** where the gas is a liquid (4 % is left): under them the planet turns as one, as Juno's and Cassini's gravity readings have it.
- **Who gets there:** creative players and spectators, by flying or `/goto jupiter -5000`. A spectator goes along with the air. The bed turns with its planet
  and whoever stands on it. In survival all of it kills long before; how a survival player could go is a proposal, not decided.
- **Its look** (`low.wgsl`): curtains of light hang in the seas, drops and gems fall in a grid that repeats unseen, the metal is folds that mirror the glow under
  them, sparks along the lines where currents meet, and the bed is blocky ground with glowing cracks. Each planet has its own colours.
- **The bands and the great storm move** (`gi_bands`): the disc's eddies ride the same winds as the air, in two sets that fade into each other every 240 s, so nothing
  is drawn out to threads; the storm turns in some two minutes at its rim, and the bands part round it.
- **In the great storm it rages** (`Deep::rage`; the developer judges whether it is intense enough): whoever hangs in it is carried along, so nothing seemed to
  move. Now short hard gusts throw him about, torn cloud and hail overtake him at 85 m/s, forked lightning strikes within 280 m about every 1.5 s, the
  view shakes and rolls up to 5.5 degrees, and it howls; in a ship a third of that. Its eye is calmer. `/goto jupiter storm` goes there.
- **Not built:** black ice, diamonds or metal as things to take home, and anything that lives or stands down there.

### Saturn, her rings and her seven round moons (ADR 0653, 2026-12-23)
The developer's call: "for sure i want all the planets and moons from the solar system added". What each moon is and holds is Claude's
choice, to be judged in play. No save or protocol change; the moons' maps are new with generation 38.
- **Saturn** has Cassini's pale bands and rings (C, B, the Cassini gap, A with Encke's), their shadow on her and hers on them. She has
  no ground; her air is `[body.deep]` with her own numbers, winds to 380 m/s at the equator.
- **Each moon is told by one thing** (`bake/saturn.rs`, `bake/titan.rs`): Mimas by the crater Herschel, Tethys by Ithaca's canyon, Dione
  by her white cliffs, Rhea by craters on craters, Iapetus by one black and one white half and the wall round his equator. Those five are
  places to see and to dig ice; only Titan and Enceladus have something that is nowhere else.
- **Enceladus** has four cracks at the south pole and twelve jets in them, which blow 62 s in every 90. Every side knows them from the
  map (`geysers::of_map`). They are drawn, as Triton's geysers now are (`plume.wgsl`, `jets=0` compares), from the ground and from space.
  **The plume catcher** on a jet's mouth fills tanks with water by the jet's own blow; it needs no wire.
- **Titan** has air one and a half times Terra's, without oxygen, at -180 C: so nothing burns there and there is no fuel in the air, though
  the seas are fuel. Dunes of soot at the equator, seas and canyons of liquid methane at the north pole, labyrinths, a cold volcano. One
  lands on the beach of the greatest sea.
  - **Her sky** is `murk` as Venus's, tuned (`TITAN`): an even orange haze one sees 520 m through, a closed deck at 560 to 980 m.
  - **Methane rain** (`methane.rs`): showers that drift with the wind, worked out from the clock alone, falling at 1.8 m/s in big
    drops. They wet nothing and harm nobody.
  - **The methane pump** stands beside a lake or a sea, takes 1.5 kW and fills tanks. The sea is not used up.
  - **Plastic from soot:** a block of soot sand gives 8 plastic in the chemical reactor, with no oil.
  - **Wings** (`phys::soar`): lift and drag of 6 m2 in the air where one is. On Titan an ape climbs by flapping; on Terra they only
    glide; with no air they do nothing.
- **A machine may name the one kind of place it works in** (`stands` in `[[furnace]]`: `methane`, `geyser`); elsewhere it stands idle and
  its window says why.
- **Not built:** ruins or crashed probes (the developer: "not yet since its all kinda lore depedent"), life, the sea under
  Enceladus's ice, the small moons.

### Titan's waves, floods, ice volcanoes and works (ADR 0697, 2026-12-24)
The developer's call: a boat, slow giant waves and islands, storms that flood the river valleys "so you choose carefully where you build", ice
volcanoes that spit slush, a plastics and fuel factory for a whole fleet; Titan stays optional. The numbers are taste defaults, to be judged in
play. Nothing new is saved or sent but the block ids (3704 to 3707) and the boat's item: all of it is worked out from the map and the clock,
by the server and each client alike, on every world that has Titan.
- **Waves** (`engine::swell`): four long trains, their pace from her weak pull, up to 4 m high where the sea is 300 m wide and more, none by a
  shore. They are the liquid's own surface (`World::fluid_surface`), so a swimmer, a boat and the drawn sea agree.
- **Floods** (`engine::floods`): a channel narrower than some 50 m that meets the open sea is a valley; the low ground nearest to it is marked on
  the map. Once in 7200 s its storm gathers for 300 s, the river rises 3.5 to 6 m in 120 s, stands 240 s, drains in 300 s. The surface slopes to
  the sea's level over 130 m at the mouths; valleys whose grounds meet flood together.
- **What it does:** machines, belts, wires, chests and doors under it are washed loose and float with what they hold; whole and cut blocks,
  multiblocks and a landed ship with all aboard stand. Never outside the marks, and never in a valley somebody had built, dug or parked in before the marks came (`World::quiet`, as the vents).
- **Ice volcanoes** (`vents::ice_vents`): the baked cold patches are vents with slush for lava, no bombs, no crust sinking. It buries builds,
  burns nothing, sets to slush crust and is shovelled up as ice.
- **The boat** (`engine::boat`): a craft of `rover::KINDS`, 16 m/s, 16 km a battery, charged by a rover charger.
- **The fuel works** (one block, `stands = "methane"`): 16 propellant canisters in 12 s from a block of ice, its hydrogen let go. **The plastic
  works**: 32 plastic from 2 soot sand in 10 s, twice the reactor's yield. Canisters press from plastic too, so a fleet needs no aluminium.
- Rejected: the flood as stored water (a valley is 20,000 columns, and it would drain into every hole for good).
- shortcut: a flood nobody has the ground loaded for harms nothing, as an eruption's lava.

### Venus, a hot planet with live air [0567, 2026-12-22]
The developer's call: Venus as a world to stand on, her air real (Jupiter's stayed faked until 2026-12-23). Generation 34 adds her as the last row
of `data/bodies.toml`; worlds made before load without her, unchanged. No save or protocol change.
- **Her row:** Terra's size x 1.05, Venus's real sun (at 0.72 of Terra's distance), a sidereal day of -243 (a negative day turns
  the other way; 0 is refused), 92 bar at the datum, 96.5 % CO2 and 3.5 % N2, no sea.
- **Her map** (`bake::venus`, version 401): a planet whose stages hold `climate` without `plates` is hot (`Planet.hot`). Kinds
  volcanic plain, tessera, shield flow, corona, pancake dome, lava channel, metal frost peak, bright crater; rock provinces found by name.
- **Her air is Terra's grid with her numbers** (`air::Params::hot`: rest temperature, molar mass, greenhouse, a closed overcast), not a
  model of its own. `Server.airs` holds one `Weather` for each body with live air besides the home; it runs only while her ground
  is loaded. Shortcut: it is not saved, she starts from her baked climate.
- **She kills:** air over 45 C scalds by its heat flux, dense air far harder (`vitals::scald`, `Harm::Scald`). A suit states what
  pressure it `holds` and its `cooler` in W/K: the space suit (20 bar, a small cooler) gives way in seconds, the hard suit (120 bar) lasts
  its battery, about 20 minutes. Claude's choice, the developer may change it.
- **Her sky** (`murk.wgsl`, `frame.rs` `murky`, `murk_colour`; amended 2026-12-23): the developer, on the first picture: "shouldn't
  it be super foggy". The haze took 450 m to a third where the horizon is 115 m off, so it was not seen. Now, under an air over
  10 bar: an orange haze, a third left at 65 m, thinning upwards to a third every 75 m from the country round the camera (`murk_foot`: high ground is as foggy as low; under a roof a quarter of it); a dim
  mottled overcast with only a broad glow for the sun; a closed cloud deck from 420 to 700 m over the datum, a whiteout inside,
  cream from above and from orbit, black sky and stars over it. The real deck hangs at 48 to 70 km and the real air near the ground is
  clearer than this: the look won. Night keeps a dim ember glow (460 C ground), since it lasts more than a day of play. `murk=0`: off.
- **The near gas** compares with its surroundings by share of their density, not by fixed grams: in air 50 times denser than Terra's
  every ripple passed the old limits, and the store filled at once. Past `FINE_CELLS` (2,000) the limits widen by the square of how
  full it is, so the faint top of a lava plume goes back to the open air instead of filling the store.
- **Smoke and heat let out in the open** past 24 m of every player (what a player is sent ends there) make no gas cells; under a roof,
  between walls or in a pit (`gas::airy`) they do to `KEEP`, 40 m, as before, so a shut room still fills. Claude's choice, for big factories.

### A gas giant, and far bodies as points of light [0174, 2026-11-20]
A new universe (world generation 6) has four bodies: Terra, Luna, Mars and the gas giant, working name **Jupiter**
(the name is the developer's to change), round the sun; worlds made before keep theirs, bit for bit. The developer's
calls: gas planets after Mars; a gas planet "can be entered and has a solid core"; its size a real giant's, about
300 Terra masses and 11 Terra radii (2026-11-18). This run makes it exist, be seen and be approached.
- **The row** (end of `data/bodies.toml`, `since = 6`): `kind = "gas"`, `parent = "sun"`, `size = 1/11` (46.7 km on
  the 4 km Terra: 67,584 columns' worth of radius, no columns of its own), `sun = 10681.8` (5 AU in its radii),
  **`day = 0.4`** (new key: a sun-circler's sidereal day in the home's days, 1080 whole turns a sky `PERIOD`; none:
  it does not turn, as Mars), **`colour`** (new key on every row: its point's colour; Terra blue, Luna grey, Mars
  red, the giant cream; grey if left out), no `ground`, `generator` or `stages` (refused on a gas row; a rocky row
  must have ground and generator). Its makeup keeps the rocky keys with a gas body's meaning: `iron = 0.8` the
  conducting fluid's (metallic hydrogen's) top over the radius, `heat = 0.9` leaves a solid core a tenth of that
  (3.7 km, between Luna's 1.15 and Terra's 4.2 km), `density = [500, 500, 1700]` the molecular gas's twice and the
  fluid's (the core reckoned at the fluid's). No mass key was needed: the densities state the mean (1114 kg/m3, the
  real one's 1326), and the interior derives the mass as it does a rocky body's.
- **From the interior** (`Interior::new`, the same rules): **300.7 Terra masses**, **48.75 m/s^2 at the cloud tops,
  2.48 times Terra's 19.62**; the pull inside the gas by the same profile (rising to the fluid's top at 0.8 R, then
  falling a little through the light gas over it, nothing at the centre); **field 3.71 of Terra's** by 0164's rule
  (liquid share 0.51 over Terra's 0.34, times a spin 2.45 times hers): stronger, not the real one's 14 times, because
  the rule is a share of the volume times the spin and stays one rule for every body. Its aurora by 0164's oval rule:
  a ring at 79.8 degrees latitude, brightness 1.94, drawn on its night side by the giant's own shader (cheap: a term
  in it; not 0164's curtains, which are the home's only).
- **Sphere of influence:** a sun-circler's is the home's (0163) or Laplace's rule from its mass and orbit scaled from
  the home's (`home x a/a_home x (m/m_home)^0.4`), whichever is larger (`World::soi`): the giant's **7.49 Mm, 160 of
  its radii**; Mars's would be 0.65 of the home's, so it keeps the home's, to the bit. A gas body's grid lies its
  index times `GAS_AT` (100,000 km) out, not `MOON_AT`, so that sphere never reaches another body's grid.
- **What a gas body is to the engine** (`Row::gas`, `Body::gas`): a `Body` with no blocks. Its grid numbers exist only
  as its radius's; no map, bake, chunks, streaming, ore, caves or save data (a save and the welcome carry it as
  `(columns, None)`). Guarded where a grid is read: `World::block`, `generated_under` and `generated_solid_under`
  answer air; `World::set_block` does nothing (so no edit, `/place` or structure lands there); `Body::height` and
  `col_height` answer the cloud tops (so `top`, `stand_point`, `/goto`, `run=stand body=3` stand there); the streamer
  makes no roots for it; F3 says "gas" under Size and Feet in. Gravity sums it with the others (a generation 6 world's
  Terra feels it, 4e-7 m/s^2; a world of 5 or before has no row for it, so its bits are as before).
- **Below the cloud tops:** real air since 2026-12-23 ("A gas giant's air is real, all the way down"). A bucket is not poured on a gas
  body (nothing would hold the water); no block can be set there, so nothing falls; rain feeds the home's reaches only and
  herds live on the home only.
  Its frame does not turn (0163's ring); its bands turn in the shader by the clock, so the clouds drift under a
  player held there at some 400 m/s at the equator. A frame that turns with its day (as the home's) is not done:
  its sphere of influence is 7.5 Mm, so the frame's own speed at its edge would be some 65 km/s, and a ship coming
  in would be handed that speed. It needs a turning inner frame of a few radii nested in the still sphere
  (`pose` and `reframe` taking a frame inside a frame, the recordings their frame index), or the floor carrying
  a held player round with the clouds (`phys::step` turning a standing player's position by the spin).
- **Drawn by the sky's shader** (`shader_sky_fx.wgsl` `giant`, in `fs_sky`; `frame::far_lights` fills `Globals::gas`):
  a sphere hit analytically per sky pixel, nothing streamed. Belts and zones even in the sine of latitude (16 rows of
  ochre, cream and rust), their edges torn by turbulence stretched along the bands and warped by itself, streaks of
  the next band, a great oval storm 22 degrees south (rust, two wound arms, a pale collar) and white ovals at 33 south;
  all in cells of a power of two metres, about two pixels of its surface and at least 1 m, so the look is the stars'
  and the aurora's blocky texels and holds detail from any distance (the turbulence's octaves reach down to the cell;
  their last five at full weight tear the band edges, shade small eddies and draw thin streaks as the cells shrink
  under some 180 m, from about 10 km over the cloud tops; none from a few radii out).
  Sun-lit with a soft terminator and a darker limb; it turns with its day from the world clock. The disc fades in from
  its point as it grows from 1.5 to 4 pixels, hides the stars, the sun and the points behind it, and is lightened by
  the air when seen through it. Only one gas body is drawn (the first). **Not on screen** (under 1.5 pixels, outside
  the frustum, or its centre under a horizon): its slot is -1 and the shader's only cost is one compare a sky pixel.
- **Far bodies are points of light** (every body, `sky::point_light`, pure and tested): the light it sends,
  `(R/d)^2 x lit share ((1 + cos phase) / 2) x (home's sun distance / its own)^2`, seen as the stars are, `5 x
  (that / 5e-10)^0.4`, at most 8, in its row's colour (each channel 0 to 1, refused otherwise), a glow 1.4 pixels
  wide as the brightest stars'; its brightest channel shows at most 1.0 (the shader's `POINT_CAP`), the others in
  their ratio, and light past that widens the glow by its square root, so a bright point keeps its hue; handed over
  to the disc between 1.5 and 4 pixels across (`disc_share`, so no jump); hidden where another body's sphere is in
  the sight line (`sky::hidden`: the eye's own horizon too), by a light sky (the stars' darkness rule) and by the
  sun's disc where it is farther than the sun (the disc too). From
  Terra at night: the giant at opposition 5.4, Mars at opposition 6.1 and at the far side 2.0, against the brightest
  stars' 1.2 to 4.2. A mesh body's disc (Mars, Luna, Terra) is drawn by its chunks once streamed.
- **Costs:** see `docs/perf-debt.md` ("A gas giant and far points").
- **Left** (each its own run): the dive (pressure, heat, wind and gas mix by depth from the interior; hull limits;
  cloud decks to fly through, drawn as volumes; what replaces the floor); the solid core as a block body (a grid
  under the gas, its own row or a part of this one, its bake and save data); moons of the giant and the body limit
  past four; gas harvesting by depth and floating platforms; the radiation belt (from the field and the spin); real
  orbits (its ring, `day` and grid placement are stand-ins); loading block bodies' chunks and maps on approach (the
  stream keeps Mars's coarse chunks though it is a point: the "Mars a body" row); 0164's curtains on any body but the
  home; a second gas body drawn; the giant casting a shadow on the sky (its eclipses of the sun for its moons).

### The drawing limits past 256 bodies lifted [0359, 2026-12-02]
The developer: "fix shortcuts". A shattered planet's fragments (0357) make worlds of dozens to hundreds of bodies;
four limits of 0354 and 0356 on what such a world draws are gone.
- **Particles, piles, debris, contact shadows and model pieces carry their body's whole GPU slot** (`fx::slot_word`),
  not a 4-bit lane: `FxGpu` grows a word (`body`; 32 to 36 bytes, the WGSL `FxP`'s `p` an `array<f32, 3>` so the
  stride is 36, not 48: the "many" pool of 16,448 is 592 KB, was 526 KB), `Piece::body` holds the slot, and the
  shaders pass it on in `FxOut::body`. `NO_BODY` (u32::MAX) is a body without a slot, culled. The lanes
  (`lanes_for`, `set_lanes`, `Globals::lanes`, `CULLED`) are gone; info's bits 8-11 are free.
- **Wind seas by layer block** (`water::Sea::place`, `gpu::keep_nearest`): the client keeps every body's sea; the
  nearest bodies with a sea hold a block of six layers in `waves_tex`, each keeping it while it stays among them, and
  a body's sea is uploaded into its block when it takes one. `Globals::waves[slot].z` is its first layer (the
  texture's side, which it held, the shader reads with `textureDimensions`). The device asks the adapter's texture
  layers: 64 blocks at most (`SEA_BLOCKS_MAX`, 57 MB of VRAM, was 14 MB for 16), 42 on a GPU with wgpu's 256. A sea
  past them is calm: so far its waves would not show.
- **Every slot can cast an eclipse**: a 256-bit mask a light (`eclipse_masks`, eight words each), in
  `Globals::eclipse` where the lanes were (the uniform's size unchanged); `n_lamps` z and w no longer hold masks.
  The shaders loop the eight words. `eclipse_masks` looks at every slot now, not 32 (256 x 256 tests a light with
  256 bodies about, on the frame thread: in `docs/perf-debt.md`).
- **A body past the 256 nearest is a point of light**: `far_lights` lists each (its centre from the camera, its colour
  times its brightness; `gpu::FarGpu`, 32 bytes) into a storage buffer of 768 (binding 23, 24 KB, `n_lamps.z` of
  them), which `fs_sky` loops after the slots' points with the same code (`far_point`), hidden by the sun and the
  giant as they are. The main bind group has 14 storage buffers.
- For 5 bodies nothing drawn changed: the fixed views as before (`lake` flaky as on main).
Replaces: 0354's lanes and its "only the first 16 get wind seas" and "only the first 32 can cast an eclipse"; 0356's
"a body past the 256 nearest is not drawn at all" and "only a body whose slot is its number has wind seas".

### The nearest 256 bodies hold the GPU's slots [0356, 2026-12-02]
The GPU holds 256 bodies (ADR 0354), a world up to 1024 (0355): every word the GPU reads a body from carries its
**slot** (`gpu::slot`), the index of `Globals::bodies`: a chunk's info and table entry, a traced instance and the
TLAS lanes, a water quad, a lamp, the far lights and the giant's index, a particle's or model's lane.
- Up to 256 bodies the slot is the body (every word as before; the fixed views unchanged). Past that the 256 nearest
  the camera have one (the home always), each keeping it while it stays among them; one that comes takes a freed
  slot (`slots_for`, once a frame before any word is packed, `set_slots`). A moved body's chunk entries are written
  again and its water quads repacked (`WaterMesh::reslot`).
- CPU-side lists (the cameras, models, the map's globe, players' proxies) stay by body.
- Shortcuts (both replaced by 0359): a body past the 256 nearest is not drawn at all, not even as a point; past 256
  bodies only a body whose slot is its number has wind seas.
- The client no longer refuses a world of more than 256 bodies (`bodies_fit` is gone).
Replaces: 0355's refusal of more than 256 bodies by the client.

### 1024 bodies: the body index a u16 [0355, 2026-12-02]
A world holds up to **1024 bodies** (`bodies::MAX`; a 1025th is refused), the developer's "limited by 1048 or
something" (2026-12-02) taken as 1024. A `Block`'s, chunk `Key`'s, `Shape`'s and `Totals`' body, the scars' and
wind seas' messages and every key built from them are a **u16**.
- Saves and messages keep their format and version: postcard writes a u16 under 128 as the one byte a u8 was, so
  every save and message of today's bodies is the same bytes (the test `a_body_past_255_keeps_its_number...`).
- A packed word keeps the body in its top 12 bits (`liquid::body_word`): its low byte in bits 56-63, where the whole
  body was, its high bits in 52-55 (a liquid column's face is in 48-51, an aquifer cell's own index under 52). A
  column or aquifer cell of a body under 256 is the number it was, so saved ones read as they are.
- The GPU holds 256 (`gpu::MAX_BODIES`, ADR 0354); the client refuses a world of more at start. Shortcut: give the
  nearest 256 the GPU's slots when a world first grows past it (stage 4b's fragments).
Replaces: 0354's 256 as the world's cap (its GPU side holds).

### 256 bodies, the GPU's packed words by lane [0354, 2026-12-02]
A world holds up to **256 bodies** (`bodies::MAX`, `gpu::MAX_BODIES`, shader_vertex.wgsl `MAX_BODIES`; a 257th is
refused), so a planet broken past its binding energy can become as many fragments as the strike gives (ADR 0340
stage 4b). The developer (2026-12-02): remove the 16-body limit, "limited by 1048 or something": the cap is to be
1024 (a wider body index in blocks, saves and messages, the next step); 256 is the GPU side of it.
- The globals' body arrays (`bodies`, `far`, `waves`) are 256 long, some 37 KB of the 64 KiB a uniform may be. A
  chunk's info has 8 bits for the body already; the G-buffer's albedo alpha (8-bit) carries it in 255ths
  (`gb_alpha`/`gb_body`); a water quad keeps the body's low 4 bits in `info` and its high 4 in the top byte of `j`
  (`water::col_j`, a column is under 2^24).
- A particle's, a pile's, a debris block's and a model piece's 4 bits hold a **lane**: up to 16 bodies the lane is
  the body (every byte as before); past that the 15 nearest the camera take lanes 0-14 (sticky, `rt::lanes_n`), the
  rest lane 15, which maps to no body (`Globals.lanes`, `fx::set_lanes` once a frame before any of them is packed),
  and the vertex shaders drop it. Shortcuts (all three replaced by 0359: a word for the slot, seas by layer block,
  a bit a slot): only the 15 nearest bodies show particles, piles, debris and models; only the first 16 get wind seas
  (`WAVES_BODIES`, the waves texture's 96 layers); only the first 32 can cast an eclipse (the masks' bits).
- Nothing drawn changed for the 5 bodies: 11 of the 12 fixed views identical; the lake view moves by 3,000 pixels
  between two runs of the same build, on main as here.
Replaces: 0175's 16 (its loading on approach holds).

### Sixteen bodies, loaded on approach [0175, 2026-11-21]
A world holds up to **16 bodies** (`bodies::MAX`, `gpu::MAX_BODIES`, shader_vertex.wgsl `MAX_BODIES`; a 17th row is
refused with "17 bodies; a world holds at most 16"), and a far block body costs next to nothing until it is near.
- **Where a body's number lives now** (no word grew, nothing on disk or the wire changed): a chunk's info word had
  8 bits for it already (`>> 8 & 255`); a particle's info word takes 4 at bits 8-11 (`fx::body_bits`), its look
  moved to 12-13 and a cube particle's face to its own flat varying (`FxOut::dir`, it had borrowed bits 12-14); a water
  quad's word 4 at bits 3-6 (`water::info`), its kind to 7-9; the G-buffer's albedo alpha (8-bit) carries it in
  fifteenths (`gb_alpha`/`gb_body`, exact for 0..15), post.wgsl reads it so. The traced scene's instance mask has
  8 bits, so bodies take **lanes**: the four nearest bodies with instances get one each (`rt::lanes`; sticky, so a
  lane never moves while its body stays among the four, and Terra and Luna alone keep the masks 1|16 and 2|32 of
  before), passed to the shader in `Body.rot1.w`; a body without a lane casts and catches no traced ray (it is the
  fifth out or farther, a few pixels at most). The shaders' loops over bodies walk the set bits of a mask (eclipses)
  or stop at the world's body count (`gas2.y`), not at `MAX_BODIES` (that cost 0.3 ms of GPU at stand). Locked by
  `a_body_past_three_survives_every_packer_and_shader` (the packers' bits for every body 0..15 on the CPU, the
  shaders' lines read from their text, as 0170 does) and `sixteen_bodies_build_and_a_seventeenth_is_refused`.
  Options weighed: 8 (3 bits) costs the same words as 16, so 16; a fifth quad word or a wider mask was not needed.
- **Load on approach** (`World::of_sources`, `Source::Later(hash)`, `world::lazy_row`): a body past the home's first
  moon with a bake (Mars) starts as a **stub**, the body before its map (grid, orbit, interior: no map, heights,
  caves, ores). `World::loader(i)` is a `Send` closure that gets the map of the hash (`Bake::for_hash`: memory, disk,
  or baked again) and runs `World::of`'s own last step on a fresh stub (`Body::on`), so it comes out bit for bit as at
  the start (`mars_loaded_late_is_mars_from_the_start`: the blocks lock 3b6b6a314af6caa5, spawn, layers; out and in
  again the same); `put` takes it in (and splices the server's ore ledger), `unload` goes back to the stub.
  The home and its moon are never lazy: Luna is about 5 pixels across from Terra, so she would stream anyway.
- **The client** streams a body only while it is at least **1 pixel** across (`stream::IN_PX`) and drops it under
  **0.5** (`OUT_PX`, the factor two the hysteresis), or while the camera is in its frame (`Streamer::seen`); the home
  and its moon stream wherever the camera is, as before, unless `drop_home=1`. (Dropping Terra's 18,000 chunks at once
  lost the GPU device: their BLAS were freed under a frame still tracing through the TLAS built before; `rt::Rt::dead`
  now keeps a forgotten BLAS four records. With it the home's drop runs clean, so sizing them out is open to a
  measured run.) Otherwise no root of
  it is walked, and on dropping every slot of it goes, its quad-buffer room and BLAS with it. A body wanted but not
  in is loaded on a thread of its own (`App::bodies_in`), put in when done, and unloaded again (its map and tables
  freed once no mesh job holds them) when the streamer has let it go and the camera is not in its frame. **No frame
  shows neither point nor ground:** the sky hands a point over to its disc only from 1.5 pixels (`sky::HAND_LO`),
  and while a lazy body is not `Streamer::ready` (no drawn walk has yet left no hole in view on it; once ready it stays
  so while it streams) its point is handed over 4 times later, from 6 to 16 pixels (`frame::held_px`): a ground still
  coming in shows the point, and one that never comes whole (a full quad buffer) shows no point on a wide disc.
- **The server** builds a lazy body only when a player is in its frame, a /goto is bound for it, or a client asks for
  its map; on a thread of its own (never the tick, never rayon's pool: `goto_mars_waits_for_its_ground_off_the_tick_and_replays`
  holds the pool), put in at the start of the tick it is done and recorded there (`Ev::Body { tick, body }`; `Ev::Lazy`
  marks such a recording; one without it replays with every body in from the start, `Server::load_all`). It never
  lets one go. **The welcome** carries every body's hash as before (`World::map_hash` answers a stub's); a local
  client makes Mars a stub at once, a remote one checks or downloads its map as every body's (kept under its name)
  and lets it go. The hash is checked when the body comes in: a map this build cannot make leaves it a stub, its
  point and an error on stderr; on the server its waiting /goto's are told so, players near it go to the spawn, a
  /goto there is refused, and the failure is recorded as a load (`Ev::Body`, so its replay fails at the same tick).
  `Ev::Lazy` is recorded only by a world with a lazy body. A map asked for a body not in is queued once a client.
  An old client meets the same welcome.
- **Arriving:** a player within `phys::HOLD_M` (200 m) over a not-loaded body's highest ground (or a step's travel) is
  held where it is on either side (`phys::held_by_a_body`), until the ground is in: a pause, not a brake (its speed
  is kept for when the ground comes, it may look round); one under the ground then (a teleport) is set on it
  (`phys::onto_ground`). /goto to one answers "going to Mars: its ground is loading" and puts the player there when
  it is. Each side holds by its own copy of the body; the server's answers win, so they differ (as corrections) only
  if the server's load is slower than the flight from the body's frame to 200 m. **A stub has no ground**: its cells
  read as air (`World::block`), and the server refuses edits, digs, buckets, pick-ups, strikes, uses and items to or
  from the ground there, saying why; a pile laid there goes to the spawn.
- **Numbers** (play build, `quick=1 seed=1 planet=6144`, interleaved with main's, `slot.sh measure`): Terra stand
  VRAM 1079 -> 823 MB, wgpu's own 776 -> 659 MB, the quad buffer 21.3 -> 14.9 MB, chunks at the load about 21800 ->
  18800, load 2.71-2.75 -> 2.42-2.68 s, frame and GPU p50 the same within noise (3.35-3.56 / 3.23-3.48 ms both);
  fly frame p50 4.23-4.27 -> 3.97-4.03 ms, p99 5.45-5.55 -> 5.03-5.10, GPU 4.17-4.21 -> 3.90-3.96, wgpu 889 ->
  769 MB, load 2.60 -> 2.14 s; orbit max 9.53-9.68 -> 9.02-9.53 ms. Standing on Mars: the same chunks (16350) and
  memory, load 1.31 -> 1.56-1.66 s (Mars built before the stand); its frame numbers are two-state on main and here
  alike (GPU p50 2.24-2.26 or 2.41, RAM about 730 or 1030-1100 MB). Arriving: the server builds Mars in 0.35-0.39 s
  (its map from the disk) off the tick, the client in 0.01 s (the map already in memory); `run=approach` (3,000 km
  to 2 m) frame max 5.8 ms, p99 4.6, no hole; `run=leave` max 5.6 ms. The body limit itself: stand and fly unchanged
  (3.55-3.57 / 3.54-3.59 ms p50).
- **Left:** the home and its moon sized out by default (above); the hold made exact on both sides (a word on
  the wire); the client's first frame of a run that starts on or
  arrives at a body before its ground is in shows its sky without it (`run=leave`'s first frame, about 0.35 s);
  the server never lets a body go; a lost load's bake on rayon's global pool shares it with the mesh workers;
  Luna and a moon of Mars or the giant made lazy too; a load cancelled when the camera turns away before it lands.

### The giant's icy moon [0176, 2026-11-21]
A new universe (world generation 7) has five bodies: the fifth is the gas giant's moon, working name **Callisto**
(the name is the developer's to change), the first body whose parent is neither the sun nor the home and the first
of `kind = "icy"`; worlds of generation 6 or before keep their bodies, bit for bit. The developer's call: "lots of
rocky and gas planets and moons"; step 6 names the giant's moons and icy bodies.
- **The row** (end of `data/bodies.toml`): `parent = "Jupiter"`, `since = 7`, `kind = "icy"`, `size = 4.0` (1536
  columns on the 4 km Terra, 48 chunks, 3 x 16 as Terra's 192 are 3 x 64; 1061 m in radius, 0.92 of Luna's, the real
  pair's 0.91), `orbit = 8.0` (the real one's 26.3 brought in, real-world logic exaggerated for small worlds, so the
  giant hangs large in its sky: 374 km, 7 giant radii over its cloud tops, in the giant's 7.49 Mm sphere), `stages = ["crust", "impacts", "ice"]`, `ground = ["dark lag", "dusty ice", "ice"]` (where no map), `air =
  false`, `colour` dark grey-brown, `iron = 0.5`, `heat = 0.0`, `density = [950, 1700, 3000]`.
- **What icy means to the interior:** the same rules as a rocky body (`Interior::new`), the keys read as a rock core
  (`iron` its radius share, `density[2]`) under a mantle of ice and rock and a crust of dirty ice: mean **1863
  kg/m3** (the real one's 1834), **1.85 m/s^2** at the ground (0.35 of Luna's 5.31, 0.094 of Terra's; a jump some
  13 m), heat 0 so no liquid core and **field 0**. `bodies::check` no longer refuses icy. An icy row with stages bakes
  on a `crust` (refused on plates) and lists no `volcanism` (refused: "not built yet on an icy crust").
- **The pose and period of a moon of any parent** (`World::of_sources`): on its parent's pose (0163's recursion: the
  giant on its sun ring, the moon on `Sky::circle` round the giant), its body -x to the parent (tidally locked: the
  same face to the giant, tested over an orbit), once a period by Kepler's law against the home's first moon, now
  times the root of the home's mean density over the parent's (`mass / radius^3`): for a moon of the home the factor
  is 1 to the bit, so Luna's MONTH and pose and every older world are unchanged (tested). The giant's moon:
  Kepler 2,950 s, rounded to PERIOD / 264 = **2,945 s, 49 minutes of play** (its day: the sun crosses its sky once an
  orbit; at the real 26.3 radii it was 4.9 hours). Its **sphere of influence** is Laplace's rule against its parent
  (`orbit x (m / M_parent)^0.4`, at most a quarter of the orbit): **4.9 km** (4.6 of its radii; the quarter-orbit rule
  would have given 94 km), inside the
  giant's; a moon of the home keeps a quarter of its orbit, to the bit. `World::locate` and `reframe` take the
  **innermost** sphere (the rows backwards: a moon comes after its parent), as spheres now nest; with disjoint
  spheres (every older world) the answer is the same. Gravity is summed as before, its parent's pull cancelled near
  it by 0041's rule.
- **Its parse rules** (`bodies::parse`): a moon's ground must clear its parent's with room for both reliefs
  (`(orbit - 1) x parent radius - its radius > share x (parent radius + its radius)`, in home radii, the share `AMP`
  over the home's radius: touching grounds are refused, "its ground would be inside its parent"); a parent below it
  or itself is refused as before; a **baked moon of a moon** is refused ("not built yet": its polar sun height would
  read its orbit in its parent's radii as the home's). The polar-shadow sun height (`luna::sun_high`) for a moon of a body that is not the home is the home's
  moon's sun disc times the home's sun distance over its system's (the giant's 5 AU: a fifth), not a disc reckoned
  from its own size and orbit; Terra's, Luna's and Mars's are as before.
- **Its bake** (`bake/icy.rs`, map version **301**): Luna's `crust`, `impacts` (no maria) and `ice` stages, then
  the two widest basins made **multi-ring** (their middles 0.9 of the basin flattened 0.7 toward their mean: the
  palimpsest; rings of troughs 2.5 m deep and 3 m to a side with low lips, the first at 1.3 basin radii, one each
  0.3 out to an angle of 1 radian, wandering 4 %), and her kinds turned into its own. Kept by 0167's **name and
  hash rule** (`mars::file` with the version of the row's bake: `seed-S-planet-N-callisto-<hash>-v301.map`; the
  hash takes every input the bake reads: the stage list, the age and, for an icy body, the bits of the sun's height
  its ice stage reads, which come from the home's and the giant's `sun` and the giant's `size`, so a changed row is a
  new file, tested; `bodies::Planet::icy` carries that height), found by hash, a server's map kept under its row's name (`mars::keep_any` by version).
  Only Terra's and Luna's exact lists keep named files; `bakemap=` still pictures a planet's crust only.
- **Its ground** (`data/biomes.toml` rows 33..=36; top, band to 4 m, below): **dark plain** dark lag / dusty ice /
  ice (the old cratered plains, 0.9 of it); **fresh ice** ice / ice / ice (young craters' floors, walls and rays);
  **palimpsest** dusty ice / dusty ice / ice (the flowed-flat middles of the ringed basins); **polar frost** frost /
  dark lag / ice (where no sun reaches). One **new block**, id **240** "dark lag" (past a gap so a row another
  branch adds at 229 does not meet it; colours and a speckle, no painting): the lag left on top as the ice under it
  went off into space, dust, grit and carbon-rich stuff (a grey-brown 0.38 with a sparse blue-white frost speckle,
  under the dusty ice's 0.78 beige with rust, over the blue ice; read on a dug face and from above): sieved for grit and carbon, sintered into bricks, a little
  water when melted. Reused: **ice** (clean water ice: water in bulk away from Terra, for drinking, air by
  splitting and fuel later), **dusty ice** (dirty ice: water when melted and filtered), **frost** (carbon dioxide:
  the real moon has it). No recipes. No plants, clutter, patches, water, caves or ore on it (`rock_field` false).
- **Loaded on approach** (0175): `lazy_row` is "past the home's first moon, not gas, with a bake", which covers it;
  nothing special-cases Mars by index or name in that path (`mars::keep_any` and `Body::rock_body`'s shortcuts
  pick by map version). From Terra it is never streamed or held (tested); `/goto callisto` answers "going to
  Callisto: its ground is loading" and stands the player on it in its frame (tested, saved and loaded again).
- **The sky from it:** nothing new. The giant is **14.4 degrees** across from its near side (28 times Luna's disc
  from Terra), drawn by its shader (lit by the sun, banded), fixed in the sky by the lock; from the far side it is
  under the horizon. Its eclipses of the sun darken the moon's ground through the shaders' per-body eclipse mask
  (`eclipse_masks`, `light`: every body's sphere over the sun's disc): filmed at the sub-giant point when the sun is behind the giant, the
  ground's mean brightness 39 out of 255 a little before and 1.3 at it; the CPU's `Sky::eclipse`
  (the sun's colour in the air, the HUD) are the home's moon's only.
- **From Terra it is not seen apart from the giant**, and should not be: at opposition (399 Mm) its 374 km orbit is
  0.94 mrad, 0.55 of a pixel at 1280 x 720 (70 degrees high), so its point falls in the giant's; its light is
  (1061 / 46700)^2 = 5e-4 of the giant's, 0.05 of its point's brightness (`point_light`'s 0.4th power). A zoom of
  two or more would part them; the giant's point would still outshine it twentyfold.
- **The stand runs:** `run=stand body=N eye=` far out (past a small moon's sphere) put the eye in its body's grid but
  outside its frame, so it was read as the inertial frame's, 10^10 m off, and the sky showed stars only (since
  be2b1df9, stand on another body; Callisto's 4.9 km sphere showed it): the eye now goes into the frame it lies in
  (`bench::pose`, tested).
- **`Body::rock_body()` is 0 for an icy map:** harmless only while an icy body has no rock field (`rock_field`
  false, nothing asks); whoever adds icy rock provinces must make it name the icy row.
- **Report:** `report=1` has a `callisto` section (kinds' shares, heights, made_hash); the globe overlay's colours
  know its kinds (`globe::ICY`), though the overlay still shows Terra and Luna only.
- **Locks:** its map seed 1 n 384 32ac890dc737b146, n 1536 7984d03437d95554; its blocks at generation 7, n 384
  (`callisto_generates_as_locked`) 4b42aadc955da137; every older hash unchanged.
- **Costs:** its bake 1.9-2.5 s once per seed; on it frame p99 2.4-2.9 ms; on Terra none seen against main (stand
  and sim, two rounds); see `docs/perf-debt.md` ("The giant's icy moon").
- **Left** (each its own run): a subsurface ocean and an ice-shell interior (an `ocean` zone in `Interior`, its
  depth from the heat; needs `heat` to mean tidal heating and a liquid layer that is water, not metal); ice
  tectonics (Europa's or Ganymede's grooved terrain: a stage of its own); rock under the ice (rock provinces with
  `body = "Callisto"`, so the column changes under 4 m), its ore (by those provinces) and caves (ice caves and
  collapse pits); more moons and a volcanic one (Io: `volcanism` on a hot icy or rocky moon, sulphur); the giant's
  radiation belt (from its field and spin, a dose by distance); real orbits (the circle and the Kepler rounding are
  stand-ins; the circle's `1/YEAR` term is the home's year for every moon); the giant lit faintly by the moon and the
  moon by giantshine; the giant's disc popping off at the limb where its centre sets under a far-side horizon.

### Mars turns [0178, 2026-11-23]
A planet round the sun that is not home turns on its pose once its row's `day` (F9 2026-11-21 "mars does not
rotate": 0163's ring never turned, so the sun crossed Mars's sky once in 1.84 Terra years). `Sky::round_sun` takes the
day in seconds (`Body::day`, `sky::period` of the row's, a whole fraction of PERIOD) and turns on the ecliptic's pole, no
tilt. Mars's row has `day = 1.0275` (the real sol, 24.66 h): 420 turns a PERIOD, 1851 s. No generation number: nothing
generated reads it; a save's positions on Mars are in its frame, so a player stays on the same ground. Its spin would
give Mars a field of 0.136 by 0162's rule (it was 0 only for want of a spin), so its row's `heat` goes from 0.15 to 0
(the core all solid, as the real one's dynamo died): field 0 as 0173 states; its pull and mass are unchanged (the inner
and outer core share one density) and no bake reads `heat`.
Shortcut: the giant's pose stays still, as its bands take their own angle in the client (`frame.rs` `far_lights`);
the client should read the pose's angle instead, then the giant turns here too.
Replaces: 0173's "it does not spin (its day is its year)" and 0174's "none: it does not turn, as Mars".
Open: Mars's axial tilt and seasons.

### Mars is the world after Luna: rock, ores, storms and a fuel reactor [0565, 2026-12-22]
The developer's calls: land on a new body and place newly unlocked machines there; chemical engines reach Luna in 5 minutes and Mars in 20.
The rest was chosen overnight in the developer's absence, all `[draft]`:
- **Mars, not a new body**: she has her map, thin air, day and place in the world since generation 5, and is the one planet chemical engines
  reach. Her five rock provinces are read from the kinds of ground her bake laid, so no map changes; her generated rock does.
- **The resource only she has**: perchlorate salt on the dry lakes. Any furnace turns it into oxygen; with aluminium and rubber it is a solid
  booster's charge. Buried glaciers give water, and Terra's hematite and copper occur too. Lava tubes at her full size: some 264 (seed 1).
- **The first machine that belongs there**: the sabatier reactor (3 x 3 x 3, 30 kW). A work may now take gases from the air (`air` in
  data/recipes.toml) and runs only where the first of them is half the air, so it idles on Terra by a rule, not by a list of worlds.
  One run gives a methane tank and an oxygen tank, which is one methalox propellant (a rich burn), so nothing is left over.
- **What it is for**: a chemical reactor puts the pair into 16 propellant canisters, a rocket's fuel with no oil or coal, and gives both tanks back.
  In a launch gantry a solid booster charge stands in for 2 canisters, for up to half of the fuel (`orbit::burns`).
- **The hazard**: dust storms (data/duststorms.toml), from the seed and the clock alone, so nothing is sent or saved. They take 92 % of the
  sunlight, clog an open suit's filters (air goes three times as fast) and close the view to some 70 m. The storm suit is sealed.
- **The look**: a tan sky by day, brown in a storm. White machines with a rust band.
No save, wire, map or generation number is raised. **A world made before gets the new ground**: her map is as it was, but the rock under it,
the ores and the tubes are made from today's rows, also round what was built or dug there. Accepted because nobody has lived on Mars yet;
once someone has, a change like this wants a generation. The rock provinces' ids are 9 to 13 (`bake::rock`), the ores `perchlorate crust`,
`buried glacier`, `lake hematite` and `sulfide copper`. Block ids 2600 to 2699 are Mars's; 2600 to 2611 are used.
Alternatives rejected: water made in the reactor's own right (then the ice has no use); a storm that wears machines down (upkeep, no choice).
Shortcuts: the air a reactor takes is not booked against Mars's whole air; her blue sunset is not drawn; perchlorate's common salt is
not given back. Open: every number, once played; whether the storm suit should also shield from radiation.

### Mercury is a body in the world [0568, 2026-12-22]

The developer, 2026-12-22: "lets also do mercury", and later "I also want robots like factorio with materials u find on
mercury". Everything below is Claude's choice in the night session, open to taste.

- **A row** (`data/bodies.toml`, since generation 35; 34 is Venus's): radius 0.383 of Terra's (2368 columns on the 4 km
  Terra), 0.387 AU, so 6.7 times her sunlight (9,090 W/m2) under a sun 2.6 times as wide. No air. Worlds made before
  keep their bodies.
- **It turns three times in two years** (row key `turns`, whole or half, in place of `day`): the real 3:2 lock. Noon to
  noon is two of its years, about 160 Terra days (80 real hours), so the line between day and night creeps some metres a
  minute and a base can live in the dawn. The year is rounded to an even count in the sky's repeat, so the lock never slips.
  Its orbit is round (the real one is a fifth out of round; the rails have no ellipses).
- **Its core is 0.81 of its radius** (the real one 0.83): the mantle's grid then reaches it in whole steps, so the metal
  sea is a few hundred metres down, nearer than on any other world.
- **Its temperatures are not set anywhere**: the dust's day (0252) under that sun and that slow a turn gives 346 C at
  noon and -184 C before dawn (the real 430 C is at its nearest to the sun, which a round orbit does not have). Under the
  ground it is the mean of the two: 41 C at the equator, 16 at 45 degrees, -16 at 65. A base at middle latitudes is mild.
- **`/goto mercury` lands at dawn**, the sun 3 degrees up: under a high sun a suited player dies in a minute.
- Trip times proposed for data/ships.toml (the approved table's rule, Mars 20/8/3): chemical 20 min, fusion 8, antimatter 3.

### Jupiter's great moons are worlds after her outermost, and her belts are the ladder in (ADR 0646, 2026-12-23)

The developer, 2026-12-23: "For sure i want all the planets and moons from the solar system added". What each moon holds is Claude's
choice of the night, open to taste.

- **Radiation belts** (`data/radiation.toml` `belt_*`, `radiation::belts`): any gas body with a field of its own has them, by the square of its
  field, falling with distance in its radii. Round Jupiter 7,000 mSv a day in the open on Io, 1,300 on Europa, 130 on Ganymede, 4 on Callisto (the
  real 36,000, 5,400, 80 and 0.1, squeezed so that Io is hard and not hopeless). Air, rock, ice, a ship's hull and a suit's `shield` (g/cm2) stop
  them as they stop a solar storm. A player is told once on the way in. Saturn, Uranus and Neptune have
  theirs by the same rule: weak but on their innermost moons (some 700 mSv a day on Puck).
- **So the moons are a ladder**, from the outermost in: Callisto in a space suit; Ganymede for some days of play; Europa dug in, or in the `belt suit`;
  Io in the belt suit alone. Each holds what the next one asks for (items-and-crafting, "Jupiter's moons").
- **Ganymede alone has a field** of its own, a tenth of Terra's, from her part molten core; it turns a tenth of the belts away.
- Nothing here names a body in code but the ore of Callisto, whose older worlds must keep their ground.
Open: every number, once played.

## The sky's clock

- **World time** is `tick / 20 Hz` seconds since the world was made; the sky is kinematic, circular orbits on rails,
  pure functions of the world's time, the same on every machine. [0022] `DAY` = 1800 s, `MONTH` = 16 days, `YEAR` =
  54 days, `PERIOD` = 432 days (it needs the year to divide it, so these are constants, not run-time parameters);
  Luna's orbit `INCLINATION` = 2 degrees. [0041, 0055]
- **Luna's body is locked**: her body -x faces Terra. [0037]

## Axial tilt and seasons

- **The planet's spin axis is leaned and fixed in the inertial frame**: one fixed rotation in front of the spin in
  `Sky::planet`. No body moves, so every eclipse is exactly as before at any season. The frames' velocities are
  numeric differences of the poses (`World::frame_vel`). `TILT` is 25 degrees (`Sky::tilt`, set by `Sky::new`). [0055,
  0060]
- **World time 0 is the northern spring equinox**; a quarter year on, the northern summer solstice (declination
  +tilt), three quarters the winter one. `tilt == 0` is the old sky bit for bit. [0055]
- API: `Sky::sun_dir`, `declination`, `hour_angle(t, up)`, `day_length(lat, decl)` (seconds the sun's centre is up).
  `/time set spring|summer|autumn|winter` (`next_season`) goes on whole days to the day nearest that point of the
  year, so the clock's hour stays. [0055]
- **`temperature(mean, swing, lat, decl, hour)`**: the place's yearly mean plus `SEASON_K` (40 K) x sin(latitude) x
  sin(declination) plus half the day's swing on a cosine warmest 2 hours after local noon. F3 shows it under "Air" at
  the feet, with the year's mean and the biome. [0055] Where the server sends the live air, F3 shows that; otherwise
  the map's mean with these terms. [0060]
- **The bake's air runs a real year with the sky's sun** and the sky's tilt (`Sky::sun_dir`, 25 degrees), at the same
  10 s step as the live grid (see sky-weather-and-water.md). [0060, amending 0055's tilt-free bake]
- The spawn's clock is mean time: the true noon wanders a few game minutes either way over the year; sunrise is 6:00
  only at the equinoxes and on the equator. [0055]

## Eclipses and Luna's look

- **Eclipses follow from the geometry**; with 2 degrees of inclination, over 10 years there are 19 solar eclipses of 34
  new moons (11 total somewhere) and 14 lunar; over 8 years nine blood moons of about two minutes (Luna crosses
  Terra's shadow at about 80 m/s). The eclipse finder steps 10 s. [0041]
- **Blood moons are rare**; a moon is red only in an eclipse. [0037, 0041]
- **The shader lights a body other than the camera's with white sunlight** (`sun_on`; the camera's body index rides in
  `sun_col.w`), because `sun_col` is the sun as seen through the air at the camera, a deep red at night. In an
  eclipse what a body with air hides of the sun comes back as `COPPER` (0.23, 0.07, 0.02) along the sunlight's own
  ray (so hills still shade it): the whole moon glows evenly copper red, about a third as bright as the sun's red
  channel. [0037] (also rendering-and-lighting.md)
- **A lamp's shadow ray aims at the point of the lamp's block nearest the surface** (a block lamp is an area light):
  `lamp_target` (shader.wgsl) works in the grid's own coordinates (the face's two angles and the log of the radius),
  clamps the ray's origin into the lamp's cell plus 2 cm, and the ray stops 1 cm short of it. [0037] (also
  rendering-and-lighting.md)
- **Night glow:** `NIGHT_GLOW` in `sky_colour`, in air at night a faint blue brighter towards the horizon (also in the
  fog's horizon colour). [0041] (also sky-weather-and-water.md)

## No tides, and real gravity stays [0540, 2026-12-21]

The developer, going through real gravity's choices (0181) one by one: "keep all but remove tides all together".
- **Kept:** Luna of the Moon's make-up (3.60 m/s^2); water falling by its body's own pull; no pull set by hand (`weight_g`
  only in `[body.old]`); every period by Kepler's law. The year and Luna's month change with the calendar
  (`docs/design/reactive-world.md`), by the sun's and Luna's rows.
- **No tides:** the sea stands at one level, `Body::sea_top`, for generation, physics, stored water and the shader.
  Honest tides were 0.55 mm, too small to see, and a metre needs a Luna and sun that break the eclipses and the year
  (sky-weather-and-water.md, 0236). Gone: `sky::Tide`, `tide_rise`, `Body::ocean`, `Ground::tide`, `Node::eta`,
  `relay`'s laying again of sleeping water, `Globals::tide`, the tide in `Air::pressure`.
- **Kept with it:** `Ground::moment`, the second what `Liquids` keeps of the ground is dropped by (`new_second`); the
  sea lying 1/8 under a layer's top, so it never flickers against one; the sea caves'
  floor a metre over the sea (`caves::FLOOR_OVER_SEA`), so they generate as they did.
- Not a tide of the sea, so unchanged: near a moon a body still feels the difference of the pulls (`World::gravity`).
- No world generation: the level moves by under a millimetre, and nothing of a tide was saved.
Replaces: 0067; 0236's stage 2; 0245's tide term; 0181's tides.

## The magnetic field

- **Where it lives:** `World::field(b)` (`world/frames.rs`) returns `bodies[b].interior.field` (Terra 1.0, Luna
  0.0119). Every reader asks it (the renderer, F3, the run's JSON line); none reads `Interior::field` directly. It is
  the one place core mining lowers it. [0164] (the number's derivation: deep-world.md)
- **Core mining must add** (not built): a counted amount of liquid metal per body, server-owned, starting at
  `Interior::liquid` (m3); `field` = interior.field x (liquid left / interior.liquid); in the save (a save version up;
  old saves read it as full), in Welcome and a delta message, with a ledger as the ore's (ADR 0063). [0164]
- **The oval rule** (`sky::aurora(field)`, pure): sin2(colatitude) = sin2(20 degrees) / field, at most the equator;
  latitude 70 degrees at field 1, 67.5 at 0.8, 57 at 0.4, 51 at 0.3, 40 at 0.2, the equator under 0.117. **Brightness
  = sqrt((field - 0.02) / 0.98)**: 1 at 1, 0.63 at 0.4, 0.43 at 0.2, none at and under 0.02 (so none on Luna). A
  stronger field draws a smaller, brighter ring. The magnetic poles are the spin poles (both hemispheres). [0164]
- **The look** (`post.wgsl` `aurora`, drawn in the clouds' pass, behind the clouds, in front of the sky and of a
  planet seen from orbit): curtains in a shell 450 to 900 m over the sea (1150 m until 2026-11-28; the developer: too tall and too bright, so the ground view's light is 70 % of the field's since then), in a band 4 degrees either side of the
  oval; marched only where the ray is in the shell and the band, up to 48 steps a piece, jittered per pixel; two
  curtains (the second poleward and dimmer); rays of 6 m with their own top, lower edge and beat (52 to 120 s);
  green low, red-violet at the top; every motion is whole turns an hour of the world clock, so every client sees the
  same. It is light only (the lighting stays sun-only). [0164] (also rendering-and-lighting.md)
- **Day and night:** faded out by the daylight in the air at the camera (`day x air` from 0.02 to 0.27, a smoothstep:
  gone with the sun above about 3 degrees under the horizon, whole by about 9 degrees) and per point by the sun's
  height there. **Under the sea level** none is drawn (the G-buffer holds no water). **With the clouds off** it still
  draws. [0164]
- **Not in view, not drawn** (`aurora::seen`): each oval's band is cut into 48 pieces, bounded by a sphere; a
  piece counts only if over the sea's horizon, where its sun is down (`au_glow` 0.05) and in the frustum; none counts:
  the brightness sent is 0 and the pass skips the march. Conservative by construction. [0164]
- **`field=x`** (the game) scales the home's field for this run: held to 0..10; anything not a finite number reads as
  1 (`frame::field_scale`, the one reader). The scaled value is in F3 (World, Field: the value, the oval's latitude
  and brightness) and the run's JSON line (`field`). [0164]
- **Left for later:** the four costs of a weak field in `deep-world.md` (compasses wander under 75 %, sun storms
  under 50 %, air and water leak under 25 %, field-driven machines); an oval skewed to the night side; its sound. [0164] (Tilted poles,
  solar storms and other worlds' auroras: built, "Every world turns, quakes and glows" below.)
- **Cost:** GPU p50 +1.9 to 2.0 ms where the oval fills half the screen at night (`docs/perf-debt.md`); none by day
  or at `field=0`. [0164]

### Real gravity: one G, Kepler's periods [0181, 2026-11-23]
A new universe (world generation 8, `world::REAL`) follows one constant of gravity (ADR 0180): `interior::constant`,
the one at which Terra's row pulls 19.62 m/s^2 at her surface (2.2364e-7 m^3/(kg s^2) on the 4 km planet; it goes as
1/radius, so `planet=` scales the whole system), and nothing after it is set by hand. Worlds of generation 7 or before
keep every number below as it was, so their saves, maps and recordings replay to the bit. Each choice is one row
value or constant; the developer kept them all (2026-12-21, "No tides, and real gravity stays").
- **Pulls:** every body's from its own mass and radius, its rock weighed by it (`weight_g` is no longer a row value;
  only `[body.old]` keeps it, the make-up a row had before generation 8). Luna has the Moon's make-up (`iron` 0.2,
  `density` [2550, 3310, 7000], a mean of 3340 kg/m3): 3.60 m/s^2, 0.183 of Terra (5.31 before; Terra's mean, 4933
  kg/m3, is lighter than the Earth's, so not 0.165).
- **The sun has a mass:** the home row's `sun_density` (default and value the real Sun's 1408 kg/m3) in the radius
  the sky gives it (`Sky::new`, unchanged): 4.86e20 kg, 307,000 Terras (the old year implied 53,800 kg/m3).
- **Every period is Kepler's** two-body period from the masses and the distance (`World::of_sources`): Terra's year
  333.85 days (54), Luna's sidereal month 23.71 days and her new-moon month 25.52 (16), Mars 615 days, the giant
  3724, Callisto 2.44 (its period no longer reckoned against the home's year). Eclipses: 6.8 solar and 5.4 lunar a
  year (1.9 and 1.4), fewer a game day (0.020 and 0.016, was 0.035 and 0.026). Moons stay locked to their own
  parent (`Sky::against` infinite). The day stays 1800 s. The sky repeats after `sky::REPEAT` = 432,000 days (was
  `PERIOD`, 432): every period a whole fraction of it, within 0.5 % of Kepler's (the old rounding bent Mars's year
  8.5 % and clamped the giant's to 0.72). A 54-day year again is `sun_density` 53,800.
- **Seasons, plants and the bake follow the year:** `season_at`, `next_season`, `clutter::{part, season, year,
  stamp}`, the live air (`Weather::new`) and `/time` take the world's `Sky::year` (each `Body::year`); Terra's map
  is **bake version 8**, its climate run over that year (`bake::get_at`; a world before 8 plays on a version 7,
  `Map::bake_v7`, which the bake also makes back for an old save's hash). Cost: the climate stage runs 334 days
  instead of 54, about 6 times its 16 s (not measured on the 4 km planet).
- **Water by its body's pull** (liquids.md step 1): `Ground::g` (`liquid::EARTH_G`, 9.81, before generation 8), the
  link speed-up, `fall_cap`, `drag_for` and `steady_speed` per body; `moves` keeps reckoning its dead band as a head
  (1.6 mm on every body). A dam break under 1.85 m/s^2 runs sqrt(19.62 / 1.85) = 3.26 times slower (3.45 measured over 10 m; the fixed
  friction a step costs the slower front more further out, 3.97 over 20 m).
- **Not changed:** sizes and distances (the spike found them at real ratios; the Roche limits are 2.8 Terra radii for
  Luna, 2.1 giant radii for Callisto, inside their orbits); gravity's fall with height and the bodies on rails
  (`World::gravity`: every body's pull from its interior with the one `k`, the square law outside; bodies are posed
  on Kepler's circles, not moved by gravity, ADR 0024).
- **Left:** the look table's stagger is still in days of the 54-day year (client `gpu.rs`, built before the world);
  Callisto's fixed 1.86 m bulge under the giant is not in its bake; no eccentricity, libration or nodal
  precession; Luna's month in `bake::luna::sun_high` reads only her orbit, unchanged.
Replaces: 0041's "Luna's day of one month (16 days)" and the hand-set `MONTH`, `YEAR` and `PERIOD` (kept for
generations before 8); 0067's 1 m tide (`TIDE_LUNA`, `TIDE_SUN`, `TIDE_HIGH`, kept for generations before 8);
0162's Luna of Terra's numbers weighed by Terra's pull; 0176's month of a moon scaled from Luna's.

### A body's mass counts what is dug (ADR 0661, 2026-12-24)
The developer's call (2026-11-30, `docs/design/reactive-world.md` stage 4).
- **The count:** every edit's block against the one generation put there, in kg by the blocks' own weights (`recipes::mass`; a turned block as the upright one, a cut piece by the share it keeps), kept per body by
  the server (`world::weight::Weigh`). The body's pull is its first one times the share of its mass left, a hundredth at least: feet, falls,
  ships, new orbits and the gravimeter all read it (`World::gravity`, `surface_g`, `mass`).
- **Felt where it can be:** nothing a player digs shows on Terra; a moon of 40 m radius loses a hundredth for some three thousand blocks, one of 80 m
  for some twenty thousand. Everybody is told in the chat at each hundredth.
- **One pull on both sides:** the server goes by a new mass only when it moved by a ten thousandth, and tells it then (`ToClient::Mass`,
  protocol 0x7A_0039). Not while cells still wait to be weighed: a crater's new rubble would count before the rock it took the place of.
- **Sixty cells a tick** are weighed: what a cell held before is worked out from the ground, dear for a strike's fifteen thousand at once.
- **New worlds only**, generation 39 (`COUNTED_MASS`): in an older world everything pulls as made. Saved by the flags' bit 1; a save of
  generation 39 without it weighs its edits again (its cut pieces as nothing).
Alternatives rejected: counting on every side (a client holds only the edits near it); booking by cause as matter does (each new way to dig
would have to be booked).
Open: what lies in chests, tanks and packs, and what loose ground weighs, is not counted; a strike's reshaped land weighs what it did, and blocks dug just before it, or put back
after it, are weighed by the ground as it is then; a cell is a cubic metre whatever its
depth; the bodies and satellites already on their ways keep their periods, and a tether its length.

### A field needs a churning core; Mars's core is liquid [0185, 2026-11-23]
The developer: Mars has a liquid outer core (it does: the real one is molten, with at most a small solid centre) and
basically no field. So liquid and spin are not enough. `Interior::field` is now liquid share x spin x **churn**, over
Terra's: churn = heat (1 - heat), the stirring a freezing inner core gives, most when half the core is frozen, none
when all of it is liquid or all solid. Mars's row is `heat = 1.0` (was 0.0, set to keep the field at 0): field 0 by
the rule, and with the deep grid of 0184 a metal sea under her mantle from generation 9. A gas body keeps the old rule
(its conducting fluid is no freezing core). Not gated by generation: only the client's aurora reads the field, and
Mars's `heat` reaches nothing in a world before 9 (no grid down there).
Alternatives rejected: a per-row `dynamo` switch (a pull set by hand in other words); churn from size and age (no
cooling model yet). Open: `heat` is still a row value; early thermal dynamos (a young all-liquid core does churn).
Replaces: 0162's field of liquid share x spin alone.

### Unmanned rockets, satellites and the first flights to Luna [0563, 2026-12-22]
The developer (2026-12-22): content between the first launch and going to the Moon, "satellites for sure and some more"; nobody works out
windows or delta-v; nobody waits for real hours. Which satellites, and every number, are Claude's picks for the developer to judge.
- **A launch is a chest filled and closed.** The launch gantry holds a carrier rocket, propellant canisters and a payload; under open sky, with
  nobody at its window, it counts ten seconds and goes. So a belt can feed it. Mission control names what is missing. Nothing is aimed.
- **Payloads** are rows of `data/satellites.toml`: survey (ore on everyone's map), mapping (uncovers the map), weather (where meteorites
  land, the next solar storm), relay (takes camera drones from 400 m to 1200, [0579]), power (15 kW a satellite to a rectenna on its side of the planet), a luna probe (surveys its landing ground,
  sends samples home, stays as a beacon), a supply pod (nine stacks to the beacon). Satellites run out of fuel, so launches go on.
- **The space station** (`server::station`) is one rigid build, held by the solver's leave at the height where an orbit takes as long as a turn of
  the planet, so it does not move in the world's own frame and can be walked in, dug and built on with what rigid bodies had already. Modules
  come as payloads and are joined to its end. Inside its first hull there is air, whatever is dug open. Its use on the ground: crystals that grow
  only there (a lab capsule, 8 a module), for solar panels of 45 %. Ships dock there to fill up (below). Not done: machines that work aboard.
- **A cargo route is two gantries and two landing pads.** Nothing is set up: a loaded gantry flies when the pad over there has room for a whole
  load, full or after five minutes; one that stops says why. The destination is a planet's moon and back until mission control sets the gantry's to another planet ([0578, 2026-12-22]): `[[planet]]` rows in
  `data/satellites.toml` say how long the trip is and what it burns (Mars 20 min, the developer's figure for chemical engines; twice the canisters). One without a
  row is out of a carrier rocket's reach. A pad gives the rocket and the pod back, so a route is paid in propellant; without one (the first pods, by the beacon) they are used up.
- **What counts is settled at lift-off** (`server::space`): a satellite is an orbit by the clock (`engine::orbit::Orbit`), a flight an arrival
  time. The rocket seen is a rigid body the solver leaves alone. No windows: a flight takes its row's `trip` whatever the planets do.
- **Formats:** PROTOCOL 0x7A_002A (`ToClient::Satellites`, `Panel::Space`). The save is not raised: `<save>.space` stands beside it, a missing one is
  an empty sky. Block ids 2700 to 2716. `<save>.space` is version 3 (the station, then each planet's
  probe and the gantries' destinations, after the rest; 1 and 2 still read). (Its button is the map's now: player-and-feel.md, "Mission control is a view of the map".)
- Not done: satellites are not recorded in replays.

### Ships go back and forth by themselves (ADR 0744, 2026-12-26)
The developer (2026-12-23): late in the game "ships landing and leaving every couple of minutes", and cheap; on 2026-12-26: "SWARM IMPROVE THE GAME". The rest is
Claude's pick, for the developer to judge (`server::cargo`).
- **Taught by flying it once.** There is no timetable and no screen: a ship knows the last two launch pads it left from, and one key at the helm (match speed's, which does
  nothing on a pad) sets it going between them. Not chosen: a list of stops on the map (a new screen, and most routes have two ends).
- **It stands where it stood.** Each end is the cockpit's cell and the way it looks, not a place on the map, so belts, loaders and what is built round a pad fit for ever.
- **Loaders beside the pad, as the fuel loader,** not funnels on the hull: any ship of any shape fits any pad. First it is emptied, then filled, then fuelled.
- **It leaves full,** or a minute after the last stack, never empty from a pad with a loader; with fuel for both ways, or for one where a fuel loader stands at the other end.
- **It never takes anyone along by surprise,** and it is no news: no count for all, no arrival. What stops it is told once, after a minute.
- The storms, stones and leaks of a trip only trouble a ship with a crew, as before.
- Saved as the named part `runs`. A ship that breaks up or loses its cockpit forgets its run.

### Orbits of any shape, picked at mission control (ADR 0611, 2026-12-23)

The developer: what is in orbit needs the sideways speed for it, and orbits come in different shapes and paths, "if you want to scan a planet"; a
satellite on a stable orbit may be worked out by a formula instead of simulated. So:
- `orbit::Orbit` is an ellipse with the body in a focus: half its long axis, how stretched, the way to its low point, the time it is there. Where it is
  comes from Kepler's equation by the clock. A test lets a thing fall round from every kind and finds it within 5 m after a round.
  `Orbit::through` gives the orbit of whatever has a place and a speed.
- Mission control sets a gantry's `Shape`: low point, high point, tilt, and which end is over the launch site. Five are ready-made, each part can be
  stepped. None set: the payload's own path, as before. A launch leaves eastward, over the gantry or as near as the tilt goes.
- What a shape changes (Claude's numbers): the strip a satellite sees widens with height up to the horizon; the least ore body a survey satellite makes out
  grows as fast; the canisters go by the speed the orbit takes (`orbit::effort`), up to about a third more. A power satellite works while it is over the horizon.
- Every orbit is over the air (1,800 m at the least on a body with air, 600 m on one without). Survey and mapping satellites went at 900 and 1,500 m;
  they go at 1,800 and 2,400 m now, and one in a save is lifted.
- A ship's helm shows `ship::Path`: its low and high point, or the sideways speed it lacks. The landing computer brakes only a fall that does not clear the ground.
- **Formats:** PROTOCOL 0x7A_0030. `<save>.space` version 5: orbits carry `ecc`, the shapes come last; older ones still read. (Its buttons are the map's now:
  player-and-feel.md, "Mission control is a view of the map".) The planned orbit is a satellite of id 0.
- The station stays on its orbit over one place: it is a build in the world's own frame.

### Trips go by way of orbits, by themselves and by hand (ADR 0680, 2026-12-24)

The developer's calls (2026-12-24): the autopilot takes sideways speed as it lifts off, orbits until the right place, burns towards its goal, is caught in the
goal's orbit and lands; and by hand that same way is the cheapest: "realistic astrophysics combined with easy/fun gameplay". The rest is Claude's, to be judged:
- **Stages** (`ship::Leg`, `server::autopilot`): up and over into a circle 2.5 km up; round to the side away from the goal, half a trip or 150 s at most; the burn; the crossing;
  the burn that has the goal catch it; 20 s round; down. The orbits come out of the trip's minutes, so the times below hold. All but the crossing is flown by the real engines.
- **The crossing** (`engine::transfer`) blends two real curves, out of the one orbit and into the other, and runs along them on a faster clock: at both ends as fast as
  the ship really goes. A real coast to Luna takes three hours. It passes no lower than 1,700 m over any ground.
- **By hand nothing is given:** the burn is cheapest where a real one is, up to 34 degrees to either side of the far side counts, and what the ship's way is off, or too fast, is burnt to mend it. A burn elsewhere widens the orbit. The goal
  catches the ship by its computer, then its pilot has it. A pilot is told when what is left only just lands the ship, and when it will not land it there.
- **Straight up and down stay** for a world too small to go round at 3 km (Phobos, Io, Dione and such), or where round takes a quarter of an hour (slower than 35 m/s).
- Format: the ends of a crossing under way are the save's part `ends`; without it a crossing goes straight, as in older saves. `Helm` has `leg`, `mark` and `last` (PROTOCOL 0x7A_0041).
Alternatives rejected: a bonus for flying the right way (not physics); real hours, or time sped up for all (others play on).
Replaces: 0572's crossing "a smooth path between where both bodies are at each moment", and its "nobody waits".

### Spaceships built of blocks, and how long a trip takes [0572, 2026-12-22]

The developer's calls: a ship is flown by hand or by itself; nobody works out a transfer window or a delta-v, or waits hours or a Mars year;
nothing goes faster than light before the third star system; and these trip times, on the world's clock, from lift-off to landing:

| Engine | Luna | Mars | Jupiter | Neptune |
|---|---|---|---|---|
| Chemical | 5 min | 20 | out of reach | out of reach |
| Fusion | 2 | 8 | 15 | 30 |
| Antimatter | 1 | 3 | 6 | 12 |

Open for the developer (Claude's picks): Venus 15 minutes on chemical engines, 6 on fusion, 3 on antimatter; Mercury needs fusion (10; antimatter 4);
Callisto as Jupiter. (The developer, 2026-12-24: a huge ship reaches Jupiter without fusion, in 40 minutes, a small one not. It burns the
`methane tank`s in its chests, one for each 25 t of its dry mass a way, and asks for both ways at the start; since 2026-12-25 it sets out with 500 blocks at least: `far` in data/ships.toml. Kerosene ships reach Mercury too.) The `fusion ship engine` is 3 x 3 x 3, 12 MN, made of a fusion engine core and radiator panels, and holds its fusion cells itself;
one ship has one kind of engine and fuel. A gas giant has no ground: a ship circles over its clouds, engines off, and the autopilot
refuses the trip without the fuel to come back. Venus's air (65 kg/m3) is climbed at a third of the usual speed or less; no kerosene ship of today's parts gets out
of it again, and the autopilot says so before the trip, but flies.

- The times are data (`[[trip]]` in `data/ships.toml`), checked against the bodies there are. No antimatter engine exists yet.
- **The crossing's clock is not real, the one exception for ships:** it follows the real curves out of and into an orbit, faster than such engines go (below). Climb, hover, landing, weight, thrust and propellant are real (845 kN at 2770 m/s of exhaust, as one kerosene engine).
- A landed ship is ordinary blocks. In flight it is one rigid body (`server::ships`), with its floor's pull aboard, so one walks about in it.
  It is what stands on `launch pad` blocks, joined to a cockpit; a ship that has flown needs no pad. A gap of one block in the pad, pad on its four sides and nothing built in it, counts as pad [draft, 2026-12-26]: the hull over it was left behind at lift-off. At most 4,096 blocks, under 64 m long.
- The computer holds the height with nothing pressed, brakes before the ground, lands the ship when nobody is at the helm, and refuses a trip the
  propellant does not reach, saying how much is missing.
- Mine, open to change: 150 kg hull blocks, 1,000 kg tanks, 250 kg canisters, 3 km as the height a crossing starts and ends.
- Larger parts are multiblocks, 3 x 3 x 3, their heart the middle of the bottom, so a ship that lands turned keeps them: an engine of the F-1's
  numbers (7.77 MN at 2580 m/s) and a tank of 27 t in a lighter shell than 27 small ones. Tanks that touch are filled as one.
- `ship life support` runs on its own fuel cell, no wire: with an oxygen tank in it, it keeps the closed cabin it stands in fit to breathe, in
  flight and landed, at the habitat air unit's figures. An open hatch or a hole loses the air. A small ship may fly without it, in suits.
- **Ships fill up at the space station** ([0588, 2026-12-23]; the developer: refuel ships at the station, so longer trips are possible). The climb to 3 km is
  the dear part of a trip and leaving from the station's height costs less, so full tanks up there reach farther. The autopilot flies up, docks at the
  station (held there, nothing to build or aim at), fills the tanks in 15 s and goes on; a trip the tanks do not reach takes the stop by itself.
  Mine, open to change: the station has tanks of its own, 80 t of propellant (the ready-made ship holds 74) and 648 kg of fusion cells a module (`[[depot]]` in `data/ships.toml`), filled by
  fuel tankers from a launch gantry; the way between ground and station takes 2 minutes, on fusion 1, and is a smooth path as a crossing is, paid as a coast to that
  height; the way down ends over level ground 150 m or more from the gantry. One berth. In creative a ship fills up for nothing.
  A goal is a `u16` in save and wire (`ship::Goal`): a body's number, 0xFFFF the station, a body's plus 0x8000 by way of the station. PROTOCOL
  (`Helm` tells the dock and the station's fuel), `<save>.space` version 4 (the station's fuel last; 1 to 3 still read).
- **The station looks like one, and a ship is seen to be docked** ([0589, 2026-12-23]; the developer: "it also says docked at the space station but i only
  see a ship hanging in space"). It was one box 13 m wide with a ship 3 m off it. A module now has solar wings 37 m from tip to tip on a mast, a white hull with
  its edges cut off, an antenna, and at the first one's end a tunnel with a dark, lit collar. A ship turns its nose to the station 14 m off and goes in slower
  the nearer it is, until its foremost cell touches the collar (`Server::port`, `Server::berth`): whatever shape it was built in, they touch and do not overlap.
  A station from before keeps its shape; ships dock at its end wall, and modules added to it have the wings.
- **A pilot sees what matters now, and picks a world by its picture** ([0590, 2026-12-23]; the developer: the cockpit was "a bit clunky with all the numbers and
  planets listed there"). In flight one strip: what the ship does, the time left, the fuel as a bar, and one line that warns or names the map key; height and
  speed only when flown by hand. The map key opens the map in its Travel view (player-and-feel.md, One map; for some hours it was a page of its own, "Where to?"): beside each world the
  minutes or what is missing, and on its card the picture, what else matters and Fly here. The server answers `ToServer::Ways` with a `ship::Way` for each, from the same
  reckoning the autopilot flies by, so the screen cannot promise what the ship refuses. Its words are few (the developer: "too much text keep it concise"):
  `short` is the minutes or the reason, `say` at most 40 letters of what else matters, often nothing. PROTOCOL 0x7A_0030. The pictures are drawn by `tools/world-pictures.py`.
- **A pad can fuel the ship by itself** (0584; the developer's yes, 2026-12-23; the details are Claude's): the `fuel loader` is a chest that touches the edge
  of a launch pad and pours one canister or fusion cell every quarter second into the tanks standing over that pad, by the same rule as a
  hand (`Server::pour`). Belts and chutes put only fuel into 12 of its 18 slots and draw only empties, so one belt loop refills them. It needs no power.
  Two ships on one pad are filled as one. Nothing new is saved: it is a chest and the tanks' propellant.
- **Fuel tanks that touch are one tank** (0587; the developer's call, 2026-12-23: "the more you place to another one, they connect into a bigger
  tank"; the details are Claude's), in any size and shape. Blocks and saves stay as they were: each block is still 1,000 kg and 60 kg of shell. Joined ones are drawn as
  one from the tanks at their six sides alone (`engine::links`, model parts named `when ...`), standing and in flight: a drum where one stands alone, rounded
  corners and flat walls for more, rims only where the whole ends. Fuel is filled lowest block first; a block dug out leaves its fuel to the rest as far
  as that has room. There is one kind of tank (the developer's
  call, 2026-12-23): the large 3 x 3 x 3 one is made no more, those in older saves still work and fill with the tanks they touch, and the rocket works makes
  eight blocks of four tank sections instead of four (27 blocks cost some 190 raw things, were 371; the large tank was 74). Open: whether that is cheap enough for a large ship.
- The look (2026-12-23, the developer: "the shape and look of the ships is not really realistic and the plume for the engines is not impactfull"):
  hulls are octagons under a one-model nose cone, with dark heat shields, legs or fins, and a ladder to the hatch, instead of boxes. An engine's fire is
  a stream of glowing cubes 20 bell radii long, laid by the client each frame (it is not particles, so it has no gap at any speed), one lamp a ship, smoke
  behind it and a bank of it over the ground. In Venus's air it looks as on Terra: Claude's pick, open.
- Not yet: ships over a cube face's seam, machines at work in flight, turning round halfway, chests opened in flight.

### Every planet and every known moon is a world of its own (ADR 0654, 2026-12-23)

The developer: "For sure i want all the planets and moons from the solar system added". World generation 38 (`world::PLANETS`) adds 30 rows to `data/bodies.toml`:
Saturn, Uranus, Neptune, Pluto and Ceres, every round moon (Io, Europa, Ganymede; Mimas, Enceladus, Tethys, Dione, Rhea, Titan, Iapetus; Miranda, Ariel, Umbriel, Titania,
Oberon; Triton; Charon) and the best known small ones (Amalthea, Hyperion, Phoebe, Puck, Proteus, Nereid, Phobos, Deimos). Older worlds keep their seven. Claude's reading:
the hundreds of nameless rocks stay out. The rest here is Claude's too, for the developer to judge.

- Sizes keep their real order against Terra, moons a little larger than real, so that each has ground to walk on. Phobos and Deimos are 176 m through: at their real size against Terra they would be 30 and 17.
- Real tilts (`tilt`), real leans of the moons' orbits (`incline`), real days in Terra's days. Saturn's inner moons lean more than real, so that Saturn's rings are not always seen edge on.
- `pull = 1.5`: the least a small world pulls, m/s2, where its own rock would give a few cm/s2. At 0.9 a jump took 17 s. Its mass follows, so its orbits and sphere stay whole.
- A new world bakes the maps of its first seven bodies only. The other maps are baked when something first wants them (a ship setting out, `/goto`, the map screen on that body); until then the save and the welcome
  say `world::UNMADE` in place of the map's hash. Every peer bakes the same map of the seed (`engine::same`), so nobody sends it. A crust's version that changes for a world already made has to raise `PROTOCOL` too: an unmade map has no hash to catch it.
- The sphere of a small moon reaches at least 4 radii and 4,000 m up, but no more than a quarter of its orbit (`frames::soi`): room for a ship to arrive and circle. So Phobos, Deimos and Charon have a least distance (`orbit_min`), and Phobos circles at 3.4 Mars radii, not the real 2.8. A ship too big to land circles a small moon close to its planet low, two radii or so up: further out (half its Hill sphere) its pull holds nothing.
- `faces`: Pluto turns once in Charon's month, so each hangs still in the other's sky, as in reality.
- **Pluto, Charon, Ceres, Phobos and Deimos** have ground of their own (`bake/dwarfs.rs`, `bake/rubble.rs`), each with what the probes found: the nitrogen heart in its cells, ice mountains on
  its west shore, methane blades and an ice volcano; Charon's canyons, its mountain in a moat and red pole; Ceres's bright salt and lone mountain; Phobos's great crater and grooves; Deimos under its dust.
- What they give (ids 3950 to 3955): methane ice (a methane tank a block), wet rock (4 give a tank of water at 600 C: Phobos fills a ship up beside Mars), white soda (glass at 1000 C), and red tholin,
  dark clay and moonlet dust to build with. No new machine, and nothing on the main path needs them.
- Trips: the approved table of 0572 stands. A moon is as far as its planet; between a planet and its moons, or two of them, a trip takes what Luna takes from home (5, 2, 1 minutes). Ceres 11, Saturn 20,
  Uranus 25 and Pluto 33 minutes on fusion (5, 8, 10, 13 on antimatter) are filled in between the approved ones.
- The map's list goes from the sun outwards and opens the moons of the planet looked at alone; the other planets say how many they have. A moon with a player on it, picked or flown to, always shows.
- **A new row's `size` halves often** (2026-12-24): its chunks a face edge have an odd part of at most 19 under the 8 km Terra (`every_body_tiles_into_few_roots`).
  Io at 110 chunks (twice 55) was half a million slots, walked in 100 ms every frame; at 112 she takes 0.2 ms. Thirteen sizes moved by up to 7 % for it.

### The plain moons have ground and landmarks of their own (ADR 0666, 2026-12-24)

The developer: "half the fun of this game will be exploring new worlds and enjoying the alien looks". World generation 40 (`world::LANDMARKS`); worlds of
generation 39 and before keep every block. What each world shows is Claude's choice, after what is known of the real one, for the developer to judge.

- **Six moons that were noise hills** (0654) have a baked crust in `bake/small.rs`, three kinds of ground and one rock province each: Amalthea, dark red, long and
  bitten by two great bowls with pale ridges; Hyperion, a sponge of deep pits with dark floors; Phoebe, soot over clean ice that shows in her crater walls and slides;
  Puck, dark ice with a blue-grey dusty side; Proteus, flat faces that meet in edges, and the great crater Pharos; Nereid, grey ice with cracks. No new blocks.
- Callisto (map version 303) has fields of bare ice spires, 16 to 52 m high, round her ringed basins and one near where a ship comes down. Rhea (752) has pale ice cliffs on one
  side and blue-grey splashes along her equator.
- **Standing shapes**: a row of `[[plants]]` may have a stone shape (`spire`, `boulder`, `table`, `shards`, `arch`, `blades`) with `stone` and `cap` blocks in place of trunk and
  leaves. The plants' own code places them, so far tiles and chunks agree with no second path. Its foot goes 3 blocks into the ground (`SUNK`). They stand on Callisto, Mimas,
  Tethys, Dione, Rhea, Iapetus, Ariel, Umbriel, Titania, Oberon and the six.
- **Older worlds**: `hills = 40` on a row reads as noise hills in a world before that generation; `crusts::OLDER` and `icy::BEFORE_SPIRES` name the map versions such a world
  bakes. Locked in `tests/same_ground.rs`.
- Natural things only: no ruins, no probes. No new material and nothing on the main path needs these worlds.

### The air ends 1,500 m up for ships too [0585, 2026-12-23]

The developer: things in orbit stay up by their sideways speed, and nothing drags them down out there. On every body with air its density and
pressure go from their real value to none at `AIR_TOP_M`, 1,500 m (`world::air_left`), the height where breath ends and the flight computer
lets go. The real air thins over 8 km, a whole planet's radius here, so it had pulled a ship at 15 km down in
4 minutes. A balloon's usual ceiling on Terra lies below that; one in very cold air, or on Venus, now stops just under 1,500 m.
One curve for all that needs air (0604, 2026-12-23, the developer: "have atmospheres be an gradient"): `air_left` is whole up to `AIR_WHOLE_M`,
800 m, over every mountain, and falls smoothly to none at 1,500 m. By it go the drag and lift of ships and balloons, the pressure water boils
at (so open water over 1,500 m boils off, as on Luna), the oxygen, sound, smoke and dust. Breathing goes by the oxygen's own pressure
(`vitals::gas_level`): hard from about 900 m, deadly from about 1,100 m. The sky's picture has its own, longer fade (rendering-and-lighting.md).
A fire, a burning machine and a light with a flame need 0.14 atmospheres of oxygen (`fire::MIN_O2`), so they go out about 1,000 m up, on Luna
and on Mars; in a room a habitat air unit keeps they burn anywhere. A torch, candle, sconce, chandelier or fireplace without oxygen stays where
it is, dark, and burns again as air comes (`World::flame_out`, asked by the client, which is told the kept rooms
near it, `ToClient::Rooms`, and stored nowhere; as under water). PROTOCOL 0x7A_0034.
Shortcuts: a fire takes no oxygen from the unit's tanks; a shut room whose oxygen a fire used up puts out the fire, not its torches; a torch
held on a ship's open deck in space burns.
Open: a stretched orbit that comes down fast makes the landing computer brake though it would miss the ground.
Free flight turns the velocity by the frame's spin (half before a step, half after) instead of adding it as a push, which had lowered a
2 km orbit by some 190 m in half an hour; now it keeps its height within 20 m.

### Lift-off is a moment: a checklist, a count and a word to everyone [0586, 2026-12-23]
The developer's call (2026-12-23): lift-off with a mission control checklist, a countdown and a message to everyone on the server.
- A ship gathered on the ground is held there (`server::liftoff`). Its pilot is told a checklist once a second; each line is go, check (flown at the pilot's own risk) or no go.
  No go: engines too weak, no fuel, a solid block within 64 m over the ship or earth inside its hull, and a trip to another body with someone aboard who has neither a cabin fit to
  breathe nor a suit with air. A ship that cannot be gathered shows all its faults on the same list.
- Jump or a world's number starts the count: 10 s for a cockpit that has never flown, 5 s after that. Sprint (it was the down key), the number again, an empty helm or a line gone to no go stops it.
  The engines light at 3; the propellant of those seconds is not counted. It climbs to 30 m by itself, then its pilot flies.
- Those within 400 m see the count. A first flight and a trip to another body are told to everyone, their count once each time a ship is boarded; a hop is told only to those near.
- Not saved: a ship saved on its pad stands there as blocks after the load, its trip called off, and its next count is the short one. Otherwise a cockpit that never left its pad keeps
  its first flight.
- Formats: `ToClient::LiftOff`, last variant, PROTOCOL 0x7A_002F. No save change.
- Reach counts the worlds and names none; the map's Travel list shows which, a name grey when the ship cannot go there and yellow when it cannot come back
  (the developer, 2026-12-25). `ship::Way::back` carries it, PROTOCOL 0x7A_004A. A giant without a way back is grey: the autopilot refuses it.
Claude's defaults, for the developer to judge: the lengths of the count, the 30 m, the block over the ship and the missing air as no go.

### Dangers on a ship's crossing (ADR 0610, 2026-12-23)
Solar storms, meteoroids and hull leaks, "but always with a warning, and never while you're logged off" (the developer, 2026-12-23).
- Meteoroids are a schedule of the seed and the crossing (`engine::dangers::met`), told 30 s ahead with the side, the place marked;
  none on the way between a planet and its station. One strikes the first block of the hull on
  its way. Only a hole in the wall of the cabin the life support keeps matters: it draws oxygen, and with the tank empty the air is gone as ever.
- "Never while you're logged off": nothing strikes or leaks unless everyone aboard is in the game and someone is (`Server::watched`). One on its way
  as somebody leaves misses. So a ship on autopilot with its owner logged off arrives as it left.
- Shelter is mass: aboard a ship in flight the cosmic rays and storms come through what its blocks weigh all round (`dangers::shade`), tanks with their
  propellant, in place of 0364's upward rays; the cabin's air no longer stops them there (a landed ship, one still on its pad and Luna's rooms: as before).
- Kept out: damage to engines, tanks or cargo, and any blow that kills. A trip is never lost to luck, only to doing nothing for minutes.
- Mine, open to change (data/dangers.toml): how often, 2.5 kg/s a hole, 12 s a robot, a storm four times Luna's out there. A robot station works aboard
  without wire. Landing closes the holes for nothing.
- Saved: the holes, behind bit 9 of the flags. On the wire: `ToClient::Danger`.

### A ship is lived in on the way, and turned by hand when its pilot wants (ADR 0639, 2026-12-23)

The developer's playtest, 2026-12-23: "We decided that travel time could be longer but u could walk and interact with the ship. right now im stuck in the
cockpit" and "cant really fly since i cant controll yaw and pitch. Add some options to have manual fly but have direction automatic like retrograde etc.."

- The crouch key gets the pilot up, between two worlds as anywhere, and the strip says so. Chests and workbenches aboard open in flight as on the ground: on the wire
  such a cell is named by a cell in the home's topmost layer (`ship::aboard_cell`), where nothing is built. Who walks about sees where the ship goes and how long yet.
- A ship in an orbit that stays keeps to it when its pilot gets up.
- **Over the air a ship waits for who gets out** (2026-12-24, filmed: up from an open cockpit the ship flew home at once and was out of sight in seconds). On any path it
  goes on with its engines off while a living player is within 1 km; with match speed on it holds its place while it has 30 % of its tanks. It lands by itself when it reaches the
  air, when braking cannot wait, a minute after everybody has gone (in an orbit that stays, not while somebody who left the server was aboard), or when its pilot picked a landing on the map.
- **Who got out of a ship over the air floats along with it** up to 150 m off (`phys::along`), and so does who comes within 30 m of one with an empty helm: at rest beside it, the walk keys move
  round it, jump and the down key up and down. As it sets out or lands they are taken in, and who leaves the server out there is found aboard. The walk stops every sideways speed at once, so without this the waiting ship still left them. It carries them when its engines push too. *Dropped: keeping one's own
  speed, true to nature: nobody without a jet suit would get back in.*
- **Manual flight** (Y, for V is the emotes, `engine::attitude`): keys turn the ship itself and its engines push only the way they point; the computer can hold still, prograde,
  retrograde, radial out or in, normal or antinormal, on 1 to 7, with the names and signs of KSP. The directions go by the velocity against the stars over
  1,500 m, over the ground below. The pilot's view turns with the ship. The other way of flying stays the default.
- The computer takes the ship back under 60 m and when two seconds later it could not stop it before the ground any more. So this amends ADR 0614's "the computer
  always keeps it upright": by hand it does not. *Dropped: letting a pilot crash by hand.* Out of propellant it still does.

### Things to do on a long flight (ADR 0674, 2026-12-24)

The developer, 2026-12-24: "For now we don't really got anything to do while in flight wich is boring"; of five ideas they chose trouble aboard to repair, life aboard (a garden, a
large window, a telescope that maps the ores ahead) and pods that skip the wait. Not chosen: stops along the way, mining from the ship.

- **A ship has a time of its own on a crossing** (`Server::ship_dt`): with everybody aboard in a `sleeping pod` it runs up to 100 times as fast, so any trip takes some 30 s, and the world's
  clock does not change. Everything a ship does by itself on the way asks `ship_dt`: its way and propellant, leaks, repairs, meteoroids, its garden. Hunger and breath go by the clock.
  *Rejected:* the night's sleep (`sleep_vote`), which turns the whole world on and would need everybody on the server in bed.
- Everybody aboard must lie down; who is logged off does not count. They are woken 45 s before the end, and by what needs hands that no robot aboard sees to.
- **Faults** (amends 0610's "kept out: damage to engines"): a crossing strains a ship at times fixed by the seed, as meteoroids come. A coolant leak halves the speed; a short circuit
  stops a life support after two minutes. Never two things that kill at once: no fault takes health, and an unmended one costs time or the cabin's air. Landing mends all.
- "A well-built ship has less of it": engines with twice the thrust the ship needs leak half as often, a second life support takes over, a builder robot mends.
- Seats and beds work in any ship in flight (`voyage::Berth`): the player is held in the ship's cells and told so, for the world has no block there.
- The garden bed is a block of soil that needs no water, sun or season, only air, so it also works in rooms on airless worlds.
- The star telescope finds ore bodies of the world ahead as a survey satellite does (`Server::tell_ore`), the largest first; one that a hole would find nothing of is passed over.
- The "large window" is no new block: `ship window`s side by side lose the bars between them.
- Other players aboard one's own ship are drawn by their place in it: by their place in the world they trailed behind a ship at hundreds of metres a second.
- The telescope aboard starts on the world ahead, holds on it as the ship turns, and does not draw the ship round it: that world stands over the ship on the first half and under
  its floor on the second, so aimed by hand it was behind a floor or a wall. A sight within half a degree counts, for it is a dot at the start.
- A small ship standing on a huge one goes by that one's time, and its crew counts among those who must lie down.
- Whoever is aboard changes frames with the ship, never by themselves (`phys::step`): a few metres from its middle they crossed a small moon's border a tick before it and were left behind.
- Formats: `ToClient::Berth`, `ToServer::Sight` (last variants), `ToClient::Voyage` with the pace and the pods, `dangers::Told.faults`; PROTOCOL 0x7A_003C. Saved: the faults, behind bit 14 of
  the flags. Block ids 3580 to 3589.
Claude's defaults, for the developer to judge: every number in `data/voyage.toml` and `[fault]` in `data/dangers.toml`.

### The engines are boosted on the way to another world (ADR 0739, 2026-12-26)

The developer, 2026-12-26: "We still dont really have anything to do during spaceflights untill i guess u got a whole arkship"; of six ideas they chose three, this one as "Balance heat
and fuel at the helm. Do it well and you arrive much sooner; push too hard and something breaks".

- Jump held at the helm between two worlds heats the engines; the ship goes faster by the square of the heat, up to six times. A bar in the pilot's strip shows the heat and a red end
  whose edge wanders, so holding a rhythm is not enough. Over 2.5 s in the red with the engines on they stop for 15 s and a coolant pipe bursts (the fault of ADR 0674).
- Only the way along the crossing goes faster (`trip.boost.pace` in `Server::cross`), not the ship's own time: breath, garden and leaks go by the clock. The last 45 s are at the ship's own speed.
- It is a wish, never a need: a trip nobody boosts is as it was, and it lets go by itself with nobody at the helm.
- It never touches what the rest of the way and the landing take, nor the way back from where nothing fills the tanks. The first time it takes what the way back needed elsewhere, a card says so.
- *Rejected:* a green band to keep a needle in, which asks for the same whatever one dares; here more heat is more speed and more risk.
- Not saved. Formats: `ship::Helm.boost`.
Claude's defaults, for the developer to judge: every number in `[boost]` of `data/voyage.toml`.

### A ship that crashes breaks where it is weakest and leaves a crater (ADR 0640, 2026-12-23)

The developer, 2026-12-23: "I also think a fast crashing spaceship doesnt cause a small impact effect and/or crater" and "The ship should also break on its
weakpoitns". The rest is a taste default, chosen in the developer's absence:

- From a knock of 15 m/s (a rough landing is under it, the computer's own touches at under 2) a ship breaks into 2 pieces, one more for every 8 m/s, 8 at the
  most. Each break goes across the plane where the fewest and weakest blocks hold the most weight (`engine::breakup`), so a neck, a row of glass or a strut goes first. Only a ship its pilot flies, or one out of propellant, breaks: what the computer does is never the player's loss.
- The pieces are debris as a windmill's or a volcano's: they tumble, and lie as blocks where they rest, so nothing is lost and all can be dug up. What chests and
  machines held lies about. The propellant goes up in a fireball that hurts nobody. *Dropped: tanks that explode and break more.*
- The hole is the meteorites' law (ADR 0345) for the ship's mass and speed: 3 to 8 m in stone, 4 to 14 m in dirt, never over 16. What stands in the bowl goes with it, as
  under a meteorite; what stands beside it is left alone. None in water or on a giant's clouds.
- Doors and beds at a break come out whole, as items. Pieces slide at 20 m/s at the most, and a large one's contact points are thinned to about 240 for the server's sake.
- Those aboard are hurt by the knock as before and thrown clear of the wreck. An airship does not break: its bag gives way.

### A ship burns as it comes in, its engines flame only when they burn, and a huge ship breaks up (ADR 0681, 2026-12-24)

The developer, 2026-12-24, to a list with both ("ships glow entering air", "true engine flames and huge ships that break"): "ALL OF THEM. great suggestions". The numbers are taste defaults, not judged yet:

- **Heat is for the eye and the ear, it harms nothing.** `engine::entry::heat`, 0 to 1, from the speed and the air's density where the body is: nothing under some 85 m/s over Terra,
  whole at 240, a little sooner in thick air (Venus) and later in thin (Mars), nothing without air or while it climbs. The client reckons it for every body it sees, so wrecks burn too, and nothing is on the wire.
  *Dropped: heat that damages, or a heat shield to build: a chore on every landing.*
- Drawn (`client::entry`): white hot air before the hull, fire along it outside its outline, a tail (since 2026-12-25 one glowing gas marched as the engines' is, no cubes;
  none of the tail near the eye of who flies the ship from behind), the hull's foremost blocks red hot, smoke from the nearest body alone. From
  far the fire is drawn larger, as a falling star is seen. The loop `ship.entry` and the shaking go by the heat and the distance.
- **Engines flame by the truth**: the server tells each ship's throttle (`ToClient::Burns`, at most 4 times a second for what changed, all that burn every 2 s). Before, the client guessed from the speed and
  a drifting or empty ship flamed.
- **A huge ship breaks up only when its tanks are empty and its path ends in the air** (`Ship::doomed`): those aboard are told in time, at 1,000 m it parts at its weakest planes (ADR 0640) into at most 8 pieces, each of which
  burns, falls and strikes with its own bang and hole; who is aboard stands on the ground unhurt, no block is lost but in the holes. On a moon without air it breaks at the ground.
  With propellant, or while someone aboard is out of the game, the air's end bears it as before.
  This amends the huge ships' orbits: "the air's end is a floor, a huge ship never crashes" holds only with fuel.

### Engine fire is a jet of gas, and the ready-made ships have fins, plates and tiles (ADR 0682, 2026-12-24)

The developer, 2026-12-24, on the film of a trip to Luna: "Make ships look nicer and the fire from the engine too". The looks are taste defaults, not judged yet:

- **One jet an engine, marched on the graphics card** (`client::flame`, flame.wgsl) in place of a stream of solid cubes: white hot at the bell, orange and torn at its edge, with the bright knots of a jet squeezed by
  the air; over the ground it spreads as a sheet. With no air it opens into a wide pale blue veil (rows `thin ...` of data/effects.toml). It goes by the same truth as before: throttle, ground, air. Cargo pods and airships' burners use it too.
  *Dropped: smaller or more cubes: they stay solid, and cost the processor.*
- **Hull skins** are painted by `tools/ship-paint.py`: plates with seams and soot, heat shield tiles, a nose with an orange stripe and a tiled tip. No new blocks.
- **The first and the large ready-made ship stand on three fins** of plain hull blocks, none on the ladder's side; they weigh a little and do nothing else.

### A ship hovers when its autopilot is switched off low down (ADR 0683, 2026-12-25)

The developer, 2026-12-25, asked whether a ship should hover instead of fall then: yes. Taken in hand (Y) under `ship::LOW` the computer still holds it up until its pilot first turns it, burns or picks a hold.
A ship that hovers with the keys let go lands once its fuel only covers coming down and 3 s more (`ship::sink`), and says so. Not in creative, whose tanks stay full.

### The pilot sees in the sky where the ship goes with its engines off (ADR 0642, 2026-12-23)

One of the proposals for flight (2026-12-23), to which the developer said "all of them". `client::path`, over 1,500 m, from the pilot's seat only:

- A line, green where the way comes round and stays; where it comes down it is amber, its last quarter red, with a red cross where it strikes. That one is drawn over the turning
  ground, so the cross stands still on the place. The client reckons it from the ship's speed; nothing new on the wire. Terrain is not looked at: it strikes at the sea's level.
- 2026-12-24, the developer on a film: "jittery and unclear". It was a row of dots, drawn from a speed told four times a second. Now the client carries that speed on between two words
  (`Track`) and begins the line where the ship is drawn; the line is solid, the ring where to burn stands between its points, and the highest, lowest and strike point and the goal have names.

### A ship lands on the place its pilot picked (ADR 0641, 2026-12-23)

For the map's landing spots. `Server::bound_at`: a body and a direction from its middle, kept with the ship (`Ship::aim`) and saved behind bit 11 of the flags.

- On the body it is on, also from the ground: up to 3 km, over to the place, down. After a trip between worlds the second hop begins by itself; from the station it comes down there directly.
- Such a hop is paid for as a throw to that place (`ship::throw`), twice where no air brakes it; for a trip to another world half way round is reckoned, since where it arrives is not known
  before. Over the place by 100 m or less it only lands. The place is forgotten on landing, by a hand on the stick, and by another trip.

### A ship nobody gave a place finds one itself (ADR 0708, 2026-12-26)

The developer: "do some more testing that each planet is visitable". Measured on three new worlds, 400 places a body (`cargo run --example stocks`): a small ship that
came straight down stood level on 48 % of Callisto, 37 % of Rhea, 33 % of Phoebe and 1 % of Hyperion; 1 % of Io was lava and 2 % of Titan methane, where it
sank to the bed. Even ground lay within 48 m of nearly every one of those places (Hyperion 90 %).

- A way down without a place picked takes the one under it as its `aim`, so `sites` moves it to the nearest even ground, as a picked one. It goes over to it on its way down (6 m/s at most), with no hop of its own. Its pilot sees the place on the map.
- Naming a world alone (`Fly here`) means the place its pilot last set off from there, told as "Lands where you left from."; the first time on a body with a probe, 24 m beside the
  probe, where the supply pods come down (`Server::known_place`). Before, a trip home ended anywhere on Terra. Only while the trip can also be paid for as if that place had been picked;
  else, and on bodies with neither, where the way in ends. A place picked on the map counts over it. Saved by name (`left`), no format change.
- `landing::Top` knows every liquid: lava is never even ground, a sea of methane is a sea; a ship floats on whatever liquid it comes down on.
- The first probe looks for a place with the most kinds of the body's ores within 600 m of it among 256 dry and level ones (4 m) on the side facing its planet, then for the levellest,
  and tells of the nearest body of each ore before a second of any. On Luna it was the levellest place alone, with whatever lay there.

### The craft's picture is its own blocks, cut open (ADR 0728, 2026-12-26)
The developer: the screen with the sides of your balloon or spacecraft "is super ugly and unclear". So the coloured squares of 0614's ship check are gone (`shipcheck.rs`):
- **A picture made from its blocks and models**, on the CPU off the frame thread, by the drawing of the guides' dioramas (`guide::shot`), once a craft. It is cut open through the middle of its
  blocks; what stands before the cut with nothing behind it stays (legs, a ladder); what flies it shows through everything, framed and named.
- **One picture**, from the side, or from behind when the weight is off to a side, which only that shows (amended by [draft] below).
- **Airships have it too**, on the ground at the wheel. They get no balance: their weight hangs under the bag wherever it is.
- No arrows under main engines or side thrusters: the picture shows them.

### A landing is got ready on the way there (ADR 0738, 2026-12-26)
The developer: "We still dont really have anything to do during spaceflights untill i guess u got a whole arkship"; of six ideas they chose this one (with two others, elsewhere) for any ship.
- **No screen of its own**: the map's Travel view, which opens on the world ahead while a ship is between two worlds. Its ground can be clicked there though it is not charted.
- **The scan** (`server::ahead`, `[scan]` in `data/voyage.toml`): the place shown on the map for 6 s; ores of 50 blocks and more within 400 m (at most half the world's radius) are found
  as a telescope finds them, and that ground is charted. The numbers are Claude's.
- **The landing spot** can be picked and changed until the ship arrives. Early on its way in is bent to come in over it; later the ship goes round to it once it is there, so it never jumps.
- **The base** (`client::lay`) is an ordinary blueprint, laid out as ordinary ghosts, only where the ship has scanned (`Server::may_lay`) and not under the ship. The map paints ghosts blue, those of robots too.
- Left out: a whole base out of nothing for who keeps no blueprints (the window then shows single blocks).
- Formats: `site::Told::Scanned` on the wire, nothing saved: a pilot's 64 newest places are kept until they leave the server, finds and ghosts stay.

### Before lift-off only what is wrong is written (ADR 0730, 2026-12-26)
The developer, of the screen at the helm with the picture above: "Better but still a lot of text and clutter". So:
- **The list** (`client::liftoff`) is one word, READY or NOT READY, the key that lifts off, and under it only what is not all right, what keeps the ship down first. The server
  still sends every line; the client leaves out the fine ones.
- **The picture** (`client::shipcheck`) has the names of what flies the craft in the colours of their frames, and nothing else: no title, sizes, second picture, lines to the names or "balanced".
- **The balance is told once**: by the picture, only when it is off (the middle of the weight, the line it belongs on, "Move weight left"); the list has it where no picture fits.
- **A craft that cannot fly has the picture too** (`Told::Unfit`, after its list), with the blocks at fault framed red and named in a word or two: "No fuel", "Too weak", "Two seats", "Wrong
  kind", "Not empty", "Not whole", or "No pad" on what stands where the launch pad belongs. A part that is missing is marked nowhere; the list says it. It stays blocks in the grid: the picture is
  made from a copy of them. Its list no longer says one fault twice.

### Engines count where they stand, mildly, and the pilot sees it on the pad (ADR 0614, 2026-12-23)
The developer's call (2026-12-23), of the proposals for flight: the ship check, match speed, the landing view, and engines that push the way they point, in the mild form.
- `engine::trim`: the middle of a ship's weight against the middle of its engines' push. Up to 0.15 of its half width off costs nothing (the ready-made ships all do); farther off it handles slower, down to
  half. The computer always keeps it upright: a lopsided ship never spins, and it lifts, climbs, burns and reaches as any other. So no ship built before falls out of the sky.
- Forward a ship pushes with all its engines have left. Braking and sliding by hand it only leans, 8 m/s2, and turns at 0.45 rad/s. The `side thruster` (ids 3450 to 3453, 100 kN, 120 kg, on
  the ship's own propellant and at no cost of its own) adds its push to the way it points, and turns the ship faster. With more than 40 m/s to shed, and whenever it lands
  itself, a ship swings its engines round and brakes with all of them, as before.
- On the pad the checklist says "Balance" and "Reach", never no go, and a picture shows the weight (`client::shipcheck`; amended by [draft] above).
- Match speed (`ToServer::Match`, `ship::Beside`): the server finds what the pilot looks at, within 3 km and 0.15 rad of the middle of the view or anywhere on a big one near by, and the computer
  holds that thing's velocity; nothing there: it stands still over the ground, which takes propellant. A new push on the stick, a trip or an empty seat ends it. Not saved.
- The landing view (`engine::landing`, `client::landing`): under 300 m, the columns under the ship from above, even when they differ by 2 layers at most. The client looks at them itself,
  0.4 ms of looking a frame at the most.
- Mirror building (`engine::mirror`, `ToServer::Mirror`): an upright plane along the look through the aimed block or beside it. The server places the other half after the first, by the same rules and
  paid the same, up to 64 blocks from where the plane was set, beyond the player's own reach. A row with `diagonal` (a hull's corners) turns as one that lies between two ways. Placing only, and no cut pieces.
- Saved ships are the robots' drawn plans: a building plan used on a cockpit draws the ship, its first corner under the cockpit. A ghost filled in by hand takes the ghost's turn.
- Formats: `Helm::trim`, `Helm::beside`, `ToServer::Match`, `ToServer::Mirror`, PROTOCOL 0x7A_0033. No save change.
Claude's defaults, for the developer to judge: every number here.

### Dials you place read the same on a wall and aboard (ADR 0615, 2026-12-23)

The developer said yes to dials with real needles as blocks, for a ship, an airship and a factory wall. A block's `dial` (data/blocks.toml) says what it shows (`engine::dials::Kind`). The server
reads the numbers (`server::dials`) and tells everyone as they change (`ToClient::Dials`): of a thing in flight one `Reading` that knows nothing of ships, four times a second and only with a dial aboard; of a
dial on a wall its one number, once a second. Nothing is saved: it is read anew. The client turns the needle, and keeps the horizon ball level from the pose it draws.

- The gauge (783), decoration till now, is the first of them: it has a recipe and a page in the journal, and reads whatever it hangs on, so one block does for a tank, a pipe, a battery and a chest.
- Height goes by its square root to 1,500 m, speed by tens to 10 km/s: one dial has to do for a landing and for a trip to Mars.
- The air dial aboard shows the oxygen left in the life support while the cabin holds its air, and else whether the air outside can be breathed.
- A dial can keep one rule out of a few of its kind (`dials::rules`): ring, or open or shut the doors that touch it. No wires and no numbers to type; what wants a wire hangs an automatic switch on the dial. The
  rule is kept as a sign's text is, so the save has no new format and it flies along with a ship. It acts as its number passes the mark, never on what already held at a load or a landing.

### A ship's gear folds away, and its blocks can be mined in flight (ADR 0634, 2026-12-23)
The developer asked for legs and ladder that draw in, and to mine a ship under way (reports 2026-12-23_20-13-20, _20-23-25, _20-17-40).
- From 80 m over the land the lowest run of legs, or of one ladder, in each column with nothing of the ship under it becomes its twins: the top
  `folded <name>`, the rest `stowed <name>` (nothing to see, not solid, same mass, drops its own block). Under 50 m, and 2 s earlier for its sinking speed, they come
  back. By itself, no key: a leg left in would be a crash. A ladder standing on a floor inside stays. They change at once, with no motion shown.
- A ship in flight can be mined, all but its cockpit and what `fitted` needs (the last engine, the last tank); placing stays refused, for the
  hull was gathered as it stood. Weight, thrust, tanks, trim and hull are worked out again; a chest's goods go to who mined it.
- Who steps off in free flight keeps the ship's velocity. During a crossing nobody can be left between two frames: they are put beside the cockpit.

### Triton's geysers are jets every side knows from the map (ADR 0649, 2026-12-23)
`engine::geysers`: a `Jet` is a mouth, a lean with the wind, a height, a gas speed and a rhythm (30 s of blowing in every 75, each its
own phase). A body has its jets from its map's version and its bake's seed (`geysers::of_map`, a line a world), so the server, the client
and the drawn plume agree and nothing goes on the wire. The gas drags an ape up toward its own speed (24 to 30 m/s at the mouth, none
at 130 to 190 m) and never holds one down. All numbers are taste defaults.
Open: the jets push apes and animals, not ships, dropped items or things in flight, and a lid built over a mouth does not stop one. The gas is
drawn, as Saturn's ice jets are, from the same list (`plume.wgsl`).

### A geyser throws all that stands in it, and what falls from the sky is seen (ADR 0698, 2026-12-24)
The developer said yes to both: geysers that throw you and your things away, and pods from the elevator you can watch. The numbers are taste
defaults, none judged in play.
- **One rule for every geyser** (`Jet::flow`, on every world with a line in `geysers::of_map`: Triton and Enceladus today): the gas goes up its
  leaning column and out of its side, so what rides off the middle comes down clear of the mouth. An ape goes along sideways only off the ground.
  Loose stacks (woken by the blow, `wake_blown`) and rovers are dragged alike.
- **Ships** feel the gas as air of 8 kg/m3 (`geysers::RHO`): on Triton it lifts some 70 t on 25 m2, and a huge ship stands. A ship that lands on a
  mouth that can lift it does not turn into blocks there: its crew get a card, and the next blow throws it. A ship parked as blocks is a building,
  and no geyser moves a building.
- **Falling cargo** (`engine::pods`): the server says once that a pod or a rocket set out (`ToClient::Aways`), each client works out where it is
  from the clock. For its own world the climber lets a pod go 25 s up (3,750 m), and it falls 35 s: round the world first, then straight down over
  its pad, its engine burning the last 9 s. From another world it comes in from 9 km. Fast in air it glows, without air it carries a blinking light.
  A supply rocket or a fuel tanker bound for a landing pad is seen the same way. How long a trip takes and what arrives did not change.
- **Mass drivers**: their packs fly off with a spark, come down into the catcher, and come up from below into one aboard a huge ship
  (`Event::Aboard`).
- shortcut: a pod picks its landing pad when it is first seen, so one whose pad fills in its last half minute lands on another than it was drawn at.

### Uranus and Neptune have air and no ground, their moons are for landing (ADR 0650, 2026-12-23)
Uranus: a pale, nearly even haze, on its side, with six narrow dark rings at the real ones' places, each some ten times as wide as in
truth so it can be seen. Neptune: deep blue, a dark spot at 20 degrees south, three faint rings. Both have the real air of Jupiter's entry
(`[body.deep]`): 1 bar at -197 and -201 C at the cloud tops, Neptune's equator blowing at 400 m/s, the fastest wind there is. Trips: Neptune 30 minutes by fusion and
12 by antimatter (the developer's); Uranus 25 and 10 (a guess); a moon takes as long as its planet.

### Every world turns, quakes and glows as the real one does (ADR 0669, 2026-12-24)

The developer, 2026-12-24: "make all moons and planets also get their relevant atmospheres, tectonics actions, magnetic field, rotation etc".
Damage stays where the map marks it from the start (their rule for Venus). The numbers are defaults to be judged.

- **Turning** (`[body.later]`, worlds of generation 40 on, `world::LIVELY`; older ones keep their sky): Mars leans 25.2 degrees and has
  seasons; Hyperion turns in 3.5 days on an axis that goes round itself in 5.66, so no two days are alike; Phoebe (0.387) and Nereid
  (0.483) turn on their own. All other moons kept one side to their planet already, as the real ones do, and Venus, Mercury, Saturn, Uranus,
  Neptune, Pluto and Charon turned as they should. A moon with its own day balances a tether by that day; over a tumbling one none can hang.
- **Quakes** (`data/quakes.toml`, engine `quakes`): 16 worlds shake, each in windows of its own from its map's seed and the world's clock, two in
  three near its faults; nothing saved or sent, no work for the server, and **they harm nothing**. The client shakes the view, rumbles,
  says one line and marks the place on the map for ten minutes. Dry cold rock rings for minutes (Luna), warm or wet rock for seconds.
  The dead worlds (Callisto, Mimas, Tethys, Rhea, Iapetus, the small rocks) stay still.
- **Faults and cracking ice** (`vents::Kind::Slips`, `Cracks`; generation 40 on): marked areas of 60 and 46 m as the vents' are, on the
  steepest and the evenest ground. A fault drops 2 to 3 m about every two hours, five times in all; ice tears open in a line of six pits, two at
  a time, about hourly. Then the place is still. Nothing outside a mark moves. Terra has none.
- **Only who is close is told** [draft, 2026-12-26]: a vent, a fault, cracking ice or a flood is told ahead to who stands within 150 m of its marks
  (`vents::TOLD_M`; 1,500 and 500 m before: on Enceladus six cards an hour said "You are safe"). Who walks into the marks while it is about to go, or
  goes, is told then to leave. Terra's volcanoes are told to who can see the plume (`events::ERUPT_SEEN`), not to the whole planet. Claude's numbers.
- **Auroras** (`[body.aurora]`, client aurora.rs): drawn for the world the camera is at, round its magnetic poles (`magnet`: Jupiter's stand 10 degrees off
  its own, Uranus's 59, Neptune's 47), Jupiter and Saturn pink to violet, Uranus and Neptune blue, Ganymede red; Io glows over its whole night, and
  Mars, with no field, in a solar storm alone. From farther than 1.6 radii a giant shows the ring its disc had. A solar storm (0185's
  schedule) makes the ovals up to 45 % wider and 2.3 times as bright, the home's too; **its calm night is unchanged**. This ends 0164's
  "left for later" of tilted poles, storms and other bodies' auroras.
- **Thin hazes** (`[body.haze]`): Pluto's, blue and layered, and Triton's: light along the horizon and round the edge, most against the sun; the stars
  stay. Seen only, no air to breathe.
- **On its card on the map** a world says its day, what its ground does and what glows in its sky, in at most three short lines.
- **Rejected:** quakes that damage what is built (the marks could not cover a whole world), and tides (the developer: none, 0540).
- **Open taste calls:** how often and how hard each world shakes, the auroras' colours and brightness, how thick Pluto's haze looks.

### Rocks fill the space between the worlds, with places of their own (ADR 0675, 2026-12-24)
The developer's call: real belts of asteroids to fill out space, no names, no exact places, not on the map; mining "maybe, we will see".
`data/belts.toml` (`engine::belts`) has the asteroid belt, Jupiter's two swarms, the Hildas, the Kuiper belt, and a few strays and centaurs, where
the real ones are, in worlds that have the body each goes round with (generation 38 has them all). A rock's place, size, shape and turn follow from the world's
seed and its number (`Id`: belt, class, room), so everyone sees the same one, nothing is saved or sent, and one can later be landed on or mined.
Far denser than the real thing, or nobody would ever see one. Scenery: nothing meets them, one that the eye comes right up to shrinks away, and none
stands nearer to a world than its moons and the ships round it go. The meteoroids that strike a ship (ADR 0610) are something else.
A crossing goes at up to thousands of km/s, where a rock of a real size (up to 384 m in radius, 1.5 km past Neptune) is gone within one picture.
So rocks stand in classes, each four times as large and as far apart as the one before, and what shows is the class that passes slowly enough to
be watched: aboard a fast ship rocks of many km, beside a slow one those really there. In empty space nothing tells the two apart.
Rejected: only real sizes (flashes, seen in the numbers); rocks that travel along with the ship (no place of their own to mine).
Open: a ship that keeps pace with a belt far from any world may see its rocks smear a little while the picture is built up over frames; they cast no
shadow; the drone and the telescope see them as the eye does.

### Rocks are solid for ships (ADR 0710, 2026-12-26)
The developer, 2026-12-25: "all these astroids are fake", and of the two ways offered to make them real the first: hitting one damages the ship, and the autopilot
steers around them. Not landing on them, nor mining. Ends "scenery: nothing meets them" of 0675 and 0676. The rest are taste defaults.
- **What is met is what is drawn** (`engine::rocks`): at the place, the size and the turn it shows at the ship's speed, made of the same 44 cubes a side. So the
  larger rocks that stand in for the small ones at a crossing's speed are as solid as the real ones.
- **The autopilot goes round them** (`rocks::round`): on a crossing the ship swings out and keeps three radii off each. That offset is worked out from its
  place alone, so nothing is saved or sent, and it lies on top of the way `transfer` has.
  It comes on over a trip's first 12 seconds and goes over its last, so a ship that sets out right among rocks may pass through one then.
- **By hand** a ship strikes them: it bounces off, and by how fast it closed the hull gets holes, one from 6 m/s and one more each 20, the engines leak coolant
  from 25, those aboard are hurt as by a fall. A meteor shield where it strikes takes it. The pilot is told up to 8 s ahead.
- It never breaks a ship up or kills anyone, unlike a crash on a world: out there no one could gather the pieces or walk home. Nothing is damaged while someone aboard is
  logged off, as with the other dangers of space (0610).
- **A ring's ice** under 2.4 m in radius stays something a ship goes through: it is too thick to steer in.
- The large real rocks turn slower than before (by their class), or their skin would go by at a crash's speed.
- Rejected: only the real sizes solid (what one sees on a trip would stay fake); balls for shapes (a ship would stop hundreds of metres off a large one).
- Open: a player outside a ship floats through them (their place would have to be foretold on the client); match speed does not hold a ship beside one.

### Rings are ice and dust, down to the single rock (ADR 0676, 2026-12-24)
The developer: "make rings and dust rings look better". Looks alone, in every world that has the planet: nothing is saved, sent or met.
- **From afar** (`ring_at`, `gi_rings` in the sky's shader): ringlets in ringlets, each size left out before it is finer than a pixel, so none springs up; the
  real gaps (Colombo, Maxwell, Huygens, Cassini, Encke, Keeler); clean ice warm, thin ice grey; a bright spot straight away from the sun; the planet's
  shadow with a red edge, the rings' on the planet, and their light on its night. Dark spokes go round over Saturn's B with her field.
- **Dust** (a row's `dust`) has soft edges and glows before the sun. `thick` makes it a cloud one can stand in (8 steps a pixel): Saturn's E round Enceladus,
  Jupiter's halo and gossamer rings. Jupiter has rings now; Uranus sheets of dust between its narrow ones and the two far ones, the outer blue; Neptune
  Lassell's sheet, and bright arcs in Adams (`clumps`). All wider or brighter than in truth where they could not be seen otherwise.
- **From near** (`engine::ringrocks`, `ring_near`): under a kilometre or so the sheet breaks up into lumps and grains, and round the eye stand single rocks of 0.25
  to 15 m, the asteroids' shapes, flashing in the sun. Each goes round as an orbit there does, so a ship that orbits along with them drifts among them and one
  that does not sees them stream by. Each is the same for everyone, by the world's seed and its number.
- The sun stands 15 degrees over the rings at least (as before): the real ones go dark for years at an equinox. At the equinox itself, where
  every new world begins, both faces are half lit; before, both were dark, and stayed so for hours of play.
- A gas planet's near air is laid over the finished sky, rings and all; so the sky leaves in the albedo's red how much of the rings stands before that air,
  and the air is left out there (`GiantSeen::before`, post.wgsl).
- Rejected: a picture painted once and laid over them (it blurs from near); rocks out to where the sheet ends (hundreds of thousands).
- Open: a moon behind the rings is drawn over them, for they are part of the sky; how strong the spokes and the glow of the dust are is a taste call.

### Meteorites fall on the worlds without air, and more of the ground moves (ADR 0711, 2026-12-26)
The developer asked whether the alien worlds are harsh enough. By numbers (`harsh_tests::how_harsh_is_each_world`) cold, heat, pressure and radiation were,
but on nineteen worlds nothing ever happened. The rest is Claude's pick, every number a taste default:
- `data/strikes.toml`: a shower of 1 to 5 meteorites, once in 10 to 25 minutes for each walker out under the open sky on a world without air (not Io,
  Europa, Enceladus or Triton). Told 25 s ahead, a red ring on the ground round what each harms. In the crater nobody lives; past its rim up to 14 of 20
  health, less farther off and through armour, none at three radii. None within 50 m of anything built, dug, parked or dropped, asked
  again as it strikes; nothing is thrown. Told to all within 160 m of the walker, and nobody it was not told to is hurt. Never for who is
  away, aboard, under a roof or in creative (`/fall` asks for one).
- From generation `world::HARSH` (43): Venus up to 30 eruptions and 18 coronae (9 and 6 before), and more slips or cracks on Luna, Mars, Mercury, Ganymede,
  Miranda, Enceladus, Dione, Ariel, Triton and Pluto (`more` in `data/quakes.toml`). Marked from the start, as before; older worlds keep theirs.
- A solar storm's dose on the open ground grows by the square of the nearness to the sun, at most four times (Mercury); never less than at home's distance.
Rejected: strikes on bases (a player away or asleep would lose work), and blast ejecta (it flies far without air and would come down on somebody's base).
Open: how often and how hard, once played.

### A dust storm jams the machines that have no roof (ADR 0717, 2026-12-26)
Offered to the developer as the first of three bigger dangers; picked for them by the coordinator while they were away, so it is theirs to change. While Mars's
dust is at least half its thickest (`jams` in `data/duststorms.toml`), a machine that makes things by wire or shaft, or digs, stands still
with no whole block or glass in the 32 blocks over it. It
is not harmed and runs on by itself, so nobody loses anything while away. What carries, serves a player or keeps them alive runs on, and no
alarm is raised for it. The card before the storm says so, the machine's panel says "put a roof over it". Nothing is saved: it follows from the clock.

### Machines on Venus are built for her heat (ADR 0723, 2026-12-26)
Her air, 460 C, was over the 120 C at which a casing cuts its machine out (0515), and nothing there can cool below it: water boils, a radiator gives
to the same air. So every machine worked in fits, half the time, a thorium reactor left its lamps dark while it burnt its rods, and the card said
to pipe water. In air of 10 bar or more (`cooling::DENSE_PA`) a casing's heat now counts over the air's: what warms by its own work slows there as at
home, no sooner. Airless worlds keep their noon: Luna's and Mercury's stops what has no roof, and now for as long as it lasts: a stopped machine
forgot its heat as soon as it was the ground's, and ran every other second. Found by leaving bases alone for hours
(`the_power_lasts_for_hours_on_every_world`). Claude's choice; the other was machines that need a cooled house there.

### Acid rain on Venus burns and stops machines without a roof (ADR 0720, 2026-12-26)
The second of the three bigger dangers, picked for the developer by the coordinator, so theirs to change. Once a day it rains acid all over Venus
(`data/acidrain.toml`), told 90 s ahead by a card. It takes a point of health in 6 s from who stands out in it, and one after another stops up to three machines
that make things, only those with no whole block or glass in the 32 blocks over them and within 150 m of the player who placed them (or first used them), there in person: a friend walking by an
absent owner's base does it no harm. Solar furnaces and reactors stand it. At a time warp or asleep it does nothing. A stopped machine
keeps all that is in it and runs again once a steel plate is used on it. Nothing is ever lost, and nothing happens to a base whose owner is away.
Rejected for now: eating blocks and ships, since it is the one danger that can destroy what somebody built. Start gentle, and see how it plays.
Save: whose the machines are and which stand stopped, a part by name (`acid`). Wire: a last row of `factory::Why`.

### Hurricanes go round Titan's poles (ADR 0721, 2026-12-26)
The third of the three bigger dangers, picked for the developer by the coordinator, so theirs to change. About once an hour a methane hurricane goes round each
pole, where her seas lie, for five minutes (`data/hurricanes.toml`), told two minutes ahead to who is in its way. Its wind, up to 14 m/s round a still eye, takes
along who walks (some 1.6 m/s), who jumps or falls (3.5, less than a walk), who flies on wings (all of it) and a boat (about 2 m/s across its keel), and the sea runs at its most. It
breaks nothing, and moves nobody who stands still, crouches, climbs, dives or has a roof, nor a boat with its brake held, its driver in a menu or nobody in it: so nobody away or idle comes
to harm. A formula of the seed and the clock (`engine::hurricane`): nothing is sent or saved. The waves keep their old limit, 4 m, which the drawing relies on.

## No longer holds

- (2026-12-24) A crossing as a smooth path straight up from one world and straight down on the other (0572), but for worlds too small to go round.
- (2026-12-23) The gas giant's cloud tops held a player and what was dropped as a floor (0174's step 6a), until the dive was built.
- (0540, 2026-12-21) Tides: 0067's sea that follows Luna, 0181's derived sizes (0.55 mm at springs), 0236 stage 2's
  tide as a force in stored water. Spikes: `prototypes/tides`, `prototypes/tide-force`.

- Fragments: bodies added at runtime [0357], moved by live gravity [0358], cut from their parent's cells [0360]. No
  planet breaks since 0404 (physics-and-destruction.md).
- (0236 stage 2, 2026-11-26) 0067's tide as a level laid on the sea: the hand-set amplitudes (`TIDE_LUNA` 0.5 m,
  `TIDE_SUN`, a metre at springs) in the worlds before real gravity (derived there too now), `TIDE_HIGH` and the sea's
  quads meshed for it (`sea_high`), the tidal band going wet and dry, `Ground::tide_epoch`'s `retide` waking stored
  water beside the sea, `tide_top`, and the client's re-mesh of tidal wet tiles every 4 s (`tidal`, `retide`).
  Sea caves keep their floor a metre over the mean (`caves::FLOOR_OVER_SEA`), so they generate as they did.
- (0181, real gravity) For generation 8 on: 0041's 16-day month and 54-day year and 0067's 1 m tide at springs
  (both kept, as they were, for the worlds before it); 0162's `weight_g` as a row value; 0163/0176's moon period
  scaled from Luna's month by density, against the home's year; `sky::period`'s rounding to 432 days.

- 0174's "the body limit stays four" (the body id in two bits of every quad, particle and model word): raised to 16
  by "Sixteen bodies, loaded on approach".

- 0026's design in `docs/design/worldgen.md` as a proposal: it was built (the bake, 0043 on).
- 0037 B's blood moons from the 40-degree tilt of Luna's orbit (16 of 432 midnights, 3.7 %, one eclipse about
  every 39 days, kept on the developer's word then): replaced by the 2 degrees of 0041.
- 0037's "Luna's gravity a fifth of Terra's, 'luna gravity at 1/5 is good'": replaced by 0041 (3.7 times less).
- 0055's `TILT` = 20 degrees: raised to 25 by 0060. 0055's "the bake's air stays without seasons" and its to-do (the
  map keeps `temp` and `swing`, F3 reads those instead of `BIOME_CLIMATE`): done by 0060 (map version 3).
- 0022's "no tilt" shortcut: ended by 0055. 0067's design figure of 10.6 minutes between highs: predates 0041's month
and day (16 minutes now).
- 0163's old two-body wiring (`planet_n, moon_n`, `World::pose` matching 0 and 1, `Save`/`Welcome`/`Ev::Start` with
  named bodies): replaced by the list formats above; the old forms are refused (0535).
- 0164's "proposed": the field and the aurora are built; core mining's amount is not.
- 0173's "Mars does not spin (its day is its year)" and 0174's "as Mars" for a row without `day`: Mars has a day and
  a sun-circler's pose turns by it (0178).
