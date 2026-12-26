# Sound

- **Status:** design, 2026-11-11 (the developer: "let's get started on sound"; sounds come "both from the
  start": made in code and from recordings). The first cut below is built (`crates/client/src/audio.rs`,
  `data/sounds.toml`); ADR 0032 records the library and the measured cost.
- What it must meet: `vision.md` ("rich 3D sound"), `fundamentals.md` (a sound starts within 20 ms of its
  action), ADR 0002 (cave reverb, material footsteps and digging, wind and water from the first playable),
  `settings.md` (the Sound page), `effects.md` (a sound starts from the same events as an effect).

## The rules
1. **Sound is presentation.** Client only, never in the server's tick, nothing in the simulation depends
   on it (principle 7).
2. **The world says what happened; the client decides how it sounds.** The same events that start an
   effect start a sound: a cell changed (so another player's digging is heard), the player's own predicted
   action the frame of the click, a step, a landing, a menu's click.
3. **A sound is a row of data** (`data/sounds.toml`, schema and test, principle 6). A row is made in code
   (layers of noise and tones, each with a filter, a pitch sweep and a fade; or a **texture**: moving air,
   `air`, and scattered drops, `drops`) **or** it is a recording: a file `data/sounds/<row's name>.wav` (or
   `<name>.1.wav`, `<name>.2.wav`... for variants) replaces the code-made sound of that name. The developer
   drops a file in where a sound feels cheap; nothing else changes.
4. **A block names its material's sound** (`sound = "stone"` in `data/blocks.toml`; stone when it names
   none). Digging stone plays `dig.stone`, walking on it `step.stone`. A new block gets sound for free.
5. **Never the frame thread, never a stall** (principle 8). Every row is rendered to samples when the game
   loads; the sound card's own thread mixes them. The game only sends small messages (play this here, the
   listener is there). A hard cap of 32 voices, the quietest dropped first.
6. **Checkable without ears** (principle 10). The mixer is one plain function: the sound card calls it,
   and so do the tests, which measure what comes out (length, loudness, where its pitch sits, no clipping,
   silence at the end). `sounds=1` prints those numbers for every row as JSON, and a play run's JSON counts
   every sound it played by name. In the game `/sound <name>` plays a row, for the developer's ears.
7. **Off where numbers must repeat:** off-screen runs open no sound card unless `sound=1`.

## How it sounds in the world
- **Where:** each voice has a place. Loudness falls with distance (a row's own reach); left and right by
  where it is around the head, with the small delay between the ears and a duller tone behind
  (headphones). *Later:* a measured head (HRTF), surround.
- **Air carries it:** the world's sounds are scaled by the air at the listener (the value the sky already
  uses), so in space only what you touch and your suit are heard, dull, as `settings.md` decides ("Sound in
  space": true, softened, full).
- **Under water** everything is dull.
- **Caves and rooms** (*second cut*): a few rays from the listener measure how closed in the place is and
  how big; that sets one shared reverb. Behind a wall a sound is duller and quieter (one ray per voice).

## The mix (2026-12-24)
- **Every sound has a place.** Beds lie under the footsteps, a machine is one voice among others, an alarm is heard over all
  of them, and a big moment (lift-off, a strike, a crash, a quake, a burst) is 10 to 20 dB over what it breaks into. The
  places in numbers: `tools/soundcheck/README.md`.
- **A big moment makes its own room:** while it is loud the world and the music go down some 8 dB (`duck`).
- **A new sound:** give it a row, add the moment it belongs to in `tools/soundcheck/scenes.toml`, run soundcheck, and set
  `mix` until it stands where the others of its kind do. A big one also gets `near` and `duck`, and something over 200 Hz,
  or small speakers play nothing of it.

## Music (2026-12-23)
- **Every world has its own calm track**, and open space has one. A piece takes two to three minutes, then 3 to 9
  minutes of quiet. The first comes a minute or two into the world, and the first landing on another world calls its
  track within a minute (never over a piece that plays). The title keeps its own `music.menu`.
- **A track is a short score in `data/music.toml`**, written by us, so there is no licence to keep: a key, chords, two
  tunes, who plays them, how big the room is. The file's header says how to write one. `crates/client/src/audio/music.rs`
  plays it on a worker thread, a little different every time, so nothing is stored but the score and no compressed
  format is needed.
- **Give a world its track:** add its name to a track's `worlds`, or write a new track. With nothing done a moon plays
  its planet's track in a key of its own and with fewer voices, and any other world plays `far`.
- **It stays behind the game:** its mean loudness is set (`LOUD`) some 4 dB under the pieces before it, it has little over 1 kHz, where steps,
  tools and warnings are, and it follows the Music slider (60 %).
- `/music <track>` plays one now, `/music` alone this world's. Tests check what can be checked without ears: length,
  loudness, silence at both ends, no gaps or clicks, no note that grinds against its chord.

| Track | Where | In a line |
|---|---|---|
| terra | Terra | a felt piano over strings, warm |
| luna | Luna | a few bells, far apart |
| mars | Mars | a plucked string and a low flute over a wide plain |
| venus | Venus | low strings, a singing bowl, voices |
| mercury | Mercury | small bright notes of glass and metal |
| jupiter | Jupiter and its moons | an organ and voices, very slow |
| saturn | Saturn and its moons | a waltz of glass |
| uranus | Uranus and its moons | five beats, a flute that leans out of the key |
| neptune | Neptune and its moons | a rolling low string, a piano |
| far | Pluto, and any world without one | a music box |
| space | over a quarter of a world's radius up | slow chords, now and then a note |

## The sounds of each place (2026-12-23)
What a place sounds of by itself (`crates/client/src/ambience.rs`, played in `frame/hear.rs`). Nothing new comes over the wire.

| Where | What is heard | Row |
|---|---|---|
| growing ground, morning | birds, three times as many as in the evening's half light | `bird` |
| growing ground, night | crickets when it is warm; an owl once or twice a minute | `crickets`, `cricket`, `owl` |
| caves | drips and the cave's air; now and then a few pebbles come down | `cave.drip`, `cave`, `cave.stone` |
| ice, on any world (`Near::ice`) | a creak or a far crack, more as the sun comes and goes | `ice.creak`, `ice.crack` |
| rock on a world without air | a knock as it warms or cools, most at sunrise and sunset | `rock.settle` |
| Mars, and any air as thin | a faint hiss, louder in a dust storm | `wind.thin` |
| Venus, and the cloud tops of a giant | a slow low wind | `wind.deep` |
| Under a giant's clouds, in its sea | a thick slow churn; the wind goes | `deep.sea` |
| In helium rain | soft ticks and a hiss | `deep.drops` |
| In liquid metal | a dull ringing, now and then a groan or an arc's crackle | `deep.metal`, `deep.groan`, `deep.arc` |
| In diamond rain | small glassy knocks, near and far | `deep.gem` |
| On black ice or a hot core | a deep hum, a creak that ends in a crack | `deep.bed`, `deep.crack` |
| in a suit, the thinner the air the more | the suit's own fan | `suit.air` |

- **Where there is no air** ice and rock are heard through the boots alone: dull, near, and only while standing on the
  ground. The setting "Sound in space" opens them up like the rest.
- **A new world gets these by what it is:** its ice by the block's name (a word `ice`), its wind by its row's
  `[body.gases]` pressure (50 Pa to 20 kPa thin, over 1 MPa deep) or by being a gas giant.

## Machines (2026-12-26)
A machine's voice is the `sound` of its model's state (`data/models/<name>.toml`), held while it works. A kind of work has a
voice of its own, so a factory is known by ear:

| What works | Row |
|---|---|
| diesel generator | `engine.diesel` |
| turbines and steam plants | `turbine.spin` |
| electric motors, charging bench, rover charger | `motor.run` |
| lathe, milling machine, machining centre, machine works | `lathe.cut` |
| mining drills, ice borer | `drill.bore` |
| quarry, tunnel borer, regolith harvester | `quarry.dig` |
| hydraulic press, extruder | `press.stamp` |
| ball mill | `mill.tumble` |
| reactors for liquids, flotation, washing | `vat.bubble` |
| arc furnace, arc welder, aluminium smelter | `arc.crackle` |
| centrifuge, isotope column | `spin.whine` |
| fridge and all that makes cold | `cold.compressor` |
| computers, chip fab, mission control | `compute.work` |
| fans, air units, cooling tower | `fan.blow` |
| uranium and thorium reactor; fusion reactor | `reactor.hum`; `fusion.hum` |
| assemblers, robot station, rocket works | `robot.work` |
| crusher, sawmill, trip hammer, bellows, pumps, shafts, boilers, dynamo | their own, older rows |

- **They are recordings,** laid into loops by `tools/machine-sounds.py`; without the file a row is made in code.
- **Each comes from its place** (`audio::hold_from`): left or right of the head, duller behind it. Machines of one kind share
  one loop, heard from where most of them stand and up to twice as loud as the nearest alone (`models::Hall`), so a hall
  sounds bigger than a workshop. At most eight kinds at once, the loudest.
- **What flies by itself** is heard the same way (`robots::heard`, `drone::drones_heard`): robots by their rotors (`robot.fly`), a
  swarm as one sound up to twice as loud as the nearest; drones by their jets (`drone.fly`), silent while they wait over
  their dock. A windmill's rotor (`windmill.turn`) swells as each blade goes past its tower, more the faster its tips go; an airship's
  propellers (`propeller.turn`) are as loud as they turn (`rigid::rotors_heard`). The pilot hears the own drone softly, louder with its speed, where there is no air too.
- **What rides:** a boat by the water along its hull and its motor (`boat.run`, in place of the rover's), a cart by its wheels on
  the rails (`cart.roll`, under the clack of each joint), both louder the faster they go; a lift by its winch while it moves with
  someone in it (`lift.run`; an empty car called to a floor is silent); the space elevator's climbers
  and its cabin by their wheels on the tower (`climber.run`), heard 200 m off. What you ride yourself is felt through the seat where there is no air.
- **Small things in a room** have a quiet voice of their own on their state `placed`, heard from 6 to 9 m and softer than any machine at
  work: a torch or wall sconce (`torch.burn`), the desk fan (`fan.desk`), a server rack (`rack.hum`), turning gears and the orrery
  (`gears.turn`), the small beam engine (`engine.toy`), puffing pipes (`pipe.hiss`), the tesla coil (`coil.zap`). Candles, lamps and
  what the wind moves stay silent.
- **A new machine** takes the row of the nearest kind of work, on its model's state `working` (the one a powered block is
  in). A test names the few that stay silent (`every_machine_at_work_is_heard`).

## Hands (2026-12-26)

Besides digging, placing, striking and eating, each a recording of its own:

- `bucket.scoop`, `bucket.pour`: once the server allows it (a refused scoop is silent); lava and molten metal lower and slower.
- `lever.throw`: a switch, breaker, clutch or funnel turned over, by whoever does it (before, a block put down). A door,
  hatch or switch aboard a ship is heard too (`swung_aboard`).
- `wrench.turn`: a copper wrench on a pipe. `drop.toss`: a thing dropped or thrown out of the
  inventory, by the one who does it.
- **An animal struck** (client `cries`): the blow (`hit.body`, or `hit.shell` on a tortoise or a crab), a small animal's higher, and its cry over
  it: its voice, a little higher when hurt and lower as it dies, or its row `<kind>.cry` where the voice would not do (a wolf's howl, a boar's
  grunt, a robin's song). Before, all of them gave the ape's own `hurt`.
- **Dressing:** `wear.cloth` (clothes, packs, wings), `wear.metal` (armour, steam gear), `wear.suit` (a suit's cloth, its lock, its air), as a
  piece goes on or off, by window or by hand. A death or a whole kit at once is silent.
- **Wings:** `wings.flap` as they open and at every stroke while the arms work them; a glide has the wind alone.

## Ships, rovers and bursts

Recordings since 2026-12-26: a ship's engines (`ship.engine`, a jet brought low), their catching fire (`ship.ignite`), coming in
through air (`ship.entry`), a wreck (`ship.crash`), a balloon's burner (`airship.burner`), the rover (`rover.drive`, `rover.knock`), the
grapple, a mass driver's shot, a burst boiler and a hull under pressure (`hull.groan`). What comes down from above has its own weight: a cargo pod or
rocket on its pad (`pod.land`), a mass driver's pack in its catcher (`pack.catch`). The blows (`BLASTS` in
`tools/machine-sounds.py`) are bent a little, as a blow too loud for the ear is.

## Animals

Every voiced animal is a recording (its row in `data/sounds.toml`, three or four calls, all of a row equally loud). Where no
recording of the animal itself was free it is a near relation, higher or lower: the goat is a sheep, the bison a cow, the fox a small
dog, the zebra a horse's neigh broken off, the camel a cow over a pig's gargle, the penguin low quacks in a row, the parrot and
the heron one crow, the gazelle a snort of air over a pig's, the crab taps of keys. The cuts are `CALLS` in `tools/machine-sounds.py`. The snake
has only its hiss, the tortoise a slow one; fish are silent.

## Weather (2026-12-06, ADR 0380)
- **Wind** (the held row `wind`, 24 s round, two decorrelated sides at `width = 0.85`, their gust in common so
  both ears swell together): three `air` layers at
  different rates and bands. Each is white noise made heavy below, through a low rumble and two band-passes
  whose centres wander (whole octaves over a gust) plus a thin whistle that opens in the strongest gusts. Its
  gust envelope is four slow swings at incommensurate whole-cycle rates (so the round has no seam and no gust
  lines up with another), near alike in strength so it does not heave like surf,
  shaped so the lulls fall deeper than a sine, with a quick flutter over them. It stays low: no more of it over
  1 kHz than the old wind had. The
  loudness already rises with the weather's wind, height and speed (`audio::wind`) and `ambience::gust` swings
  it slower. What changed: it was three static noise bands with sine tremolo on a 12 s round, which read as a
  fan.
- **Rain** (row `rain`, 24 s; under a roof `rain.in`, 20 s): a field of `drops` — thousands of short rings and
  noise ticks scattered at random times, pitches and strengths, a near patter, a far wash and bright hard
  ticks over it, steady to within 2 dB. Two uncorrelated sides, so it falls around
  the head. `rain.in` is a lower, duller field (a tenth of it over 1 kHz), with a few long drips of a gutter.
  What changed: it was a 4 s band of filtered noise, which read as static.

## First cut (built, ADR 0032)
- The system: rows, code-made sounds, recordings, the mixer, places, the cap, the checks of rule 6.
- Sounds: digging and placing by material (also other players'), footsteps and landing by the block
  underfoot, the menu's hover and click, wind that grows with height and speed, the hotbar's tick.
- **So the ear does not tire** (bug report 2026-11-11_12-56-13, "audio fatigue relief, this goes for all
  sounds"): a row never plays the same take twice running; each take of a one-shot differs in its noise,
  its layers' pitch, length and weight; each play is up to 15 % louder or softer and varies in pitch by
  the row's `pitch`. A footstep is a heel and, a moment later, a toe, in eight takes (on dirt one recorded take).
- **Landing:** a step; from two blocks up the row `land` thumps under it, louder and lower the further
  the fall (`audio::thump`, by the metres fallen, so it holds under any gravity). Dust at the feet
  waits for the effects system.
- **The title plays music, not wind** (`music.menu`, a 32 s round of slow chords made in code like the
  rest; the Music slider, 60 %). In a loop a layer with a decay is a note that rings round the loop's end.
- **The review page:** `python -I tools/review_pages.py` writes `out/review/sound-bench.html`, where every
  row is made by a port of the game's recipe (the same numbers as `sounds=1`), heard, changed and given
  a verdict; its "Copy my review" is what comes back.
- Settings, page Sound: master, world, footsteps, interface (0 to 100 %), mute in the background, sound in
  space.
- The play run's JSON gains `audio`: the device, its delay in ms, the most voices at once, the mixer's
  longest call.

## Later, on the same system
Cave reverb and walls (second cut); water (shore, pouring, swimming); creatures; voice chat with
the dedicated server; subtitles for sounds with their direction.

## Open
- The exact step length and loudness of each sound: tuned by the developer's ears in the first playtest.
- The delay: 44 ms at worst on the developer's headset through the system's shared mixer, over the 20 ms
  `fundamentals.md` asks for (ADR 0032 has the ways down).
