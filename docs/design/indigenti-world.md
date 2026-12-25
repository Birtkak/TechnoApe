# The Indigenti's living world

- **Status:** a plan, 2026-12-25, waiting for the developer's yes. **Nothing of it is built.** The story it belongs to is `lore.md`, "The
  ending, and the game after it". The same plan for reading, with sketches: https://claude.ai/artifact/F2KsCFhPCpX1GRiz3P7oRS
- **The developer's words** (2026-12-25): "I want them to have a whole as complex world as terra y'know. And have their planet be FILLED with old
  broken structures that then get fixed. I want it to be like super awe breaking when u land on the planet. no factorio games
  really have a full city world with smart npcs. i want to be able to interact with them. visit and watch their factories and what not".
- **All below is Claude's proposal** unless it is marked otherwise.

## The world
- **Terra's size** (4 km), all of it once city, seas aside: some 60,000 buildings, one in ten over 100 m, in the sketch's numbers.
- **It always shows its star the same side**, as planets this near a red dwarf do. One side burns, one is frozen, and the people
  live in the band between, where the big red sun never leaves the horizon: an endless sunset with long shadows.
- **What stands over the city:** a row of 250 m arches, once the rail that threw their ships up; the hall where the people vote; and in
  the sky their broken industrial world with its trail of pieces, from the accident with their own antimatter.
- **As complex as Terra:** the hot side (dead sun farms), the frozen side (towns under ice), dry seas with ships on the bed, tunnels and works
  under the streets. Its rock has next to no metal; what metal there is stands in the ruins, and it is theirs.
- **Flares:** their star flares now and then. A horn sounds, everybody goes in, and an ape outside has to as well (radiation is built, ADR 0364).

## The landing
1. From orbit: a whole world of streets, dark, with one spark of light.
2. Down through the arches, between towers with their tops gone. The voice is quiet.
3. The one lit street. People stop, and look up.
4. The doors open. The first thing they say is sorry.

## The people
- **Tall and thin, in cloth mended many times.** They speak in the mind, so their words are text and pictures and need no recorded voices.
- **A real life each:** a name, a home, work, friends and a day they live by. It is worked out from the seed and the clock, so it costs
  nothing while nobody is near, and somebody followed home really lives there.
- **They know what is going on:** what was brought, what was mended last, what their works lack, whether they met you before and what you
  said. Talk is built from those facts with written lines, as the journal's.
- **What you can do with them:** talk, ask the way (they walk you there), ask what is needed, be shown round their works, get a gift,
  sit in at a vote.
- **Not a chatbot.** A language model would need an account and the internet, cost money by the word and break the story. It stays possible later.
- ADR 0303 ("AI apes are for play-testing only") holds for apes. These are other people, in their own city.

## Their works
- Each district has works that run on the game's own recipes: furnaces, presses, looms, farms under glass. Their goods come from what was
  delivered, and what they make is what mends the next house.
- A gallery runs along each, to walk and watch from. Workers tend the line. Without goods it stands still, and the foreman says what it lacks.
- Near a player the line really moves. Far away it is a sum on a ledger, as for the player's own far factories.

## Mending
- The world is some 1,700 **districts** of 400 m. Each has a stage: **ruin, power, cleared, rebuilt, alive** (children, trees, trams, music).
- A delivery is for a district of the player's choice, on the map. Antimatter gives power; metal, glass and food the rest; machines its works; whole
  hulls their first ship.
- **It is seen being done:** cranes, robots and people take rubble away and a house rises storey by storey, over minutes, not at a stroke.
- The wall in the hall shows how many live there. It goes up for the first time.
- They give knowledge back at set steps (faster belts, better robots, at the end a gate between two worlds: the developer's to choose).

## What is hard, and how

| Question | Answer |
|---|---|
| A planet of buildings | A pure function of the seed, the place and the district's stage, as the monolith is (`world/monolith.rs`). Nothing is stored. |
| Saving the mending | A stage and a time a district: under 20 KB for the whole planet. What a player digs or builds is kept as edits, as everywhere. |
| A player's own block where a house rises | The house leaves it out. Districts people live in refuse digging, as a claim does; ruins are free to dig. |
| How many people | Terra's animals cost 5.3 us each a tick and at most 600 are awake (docs/perf-debt.md): 3.2 ms of the 50 ms tick, for all players together. So up to 150 full people round each of 4 players. Beyond some 60 m they are walkers the client draws from their timetable. |
| Drawing it | Tried 2026-12-25 with the sketch's generator in the engine's own mesher and streamer (throwaway, 4 km planet): 2.2 M quads and 1,775 chunks in the street, 1.8 M over the roofs, 1.0 M at 600 m, 0.18 M at 5 km up. Terra at its start, same settings: 2.9, 2.4, 0.9 and 0.17 M. So the amount is no more than Terra's. Not measured: frame time on a graphics card, above all light and shadow through that many windows. |
| New blocks | Ids end at 4095 and few are free, so the city is built mostly of blocks the game has, in its own colours. |
| Finding their way | The streets are a grid the generator knows, so a way is worked out from it and not searched for block by block. |

How others do it: Assassin's Creed Unity put 10,000 people on screen with only 40 real minds at a time
([GDC talk](https://www.gdcvault.com/play/1022141/Massive-Crowd-on-Assassin-s)).

## The first piece: one street
Built 2026-12-25, not judged by the developer yet. It is a world of its own (`city=1`, or New world, Land: Indigenti city), not a body in normal worlds:
there it would stand in the sky and on the map and give the story away. One district of about 400 m has people; ruins fill the rest of the planet:
- the hall, the arches, the sunset and the broken world in the sky;
- one lit street with some 30 people who live their day, know your name and can be talked to;
- one works to walk through;
- the city is a pure function of the place (`crates/engine/src/world/city.rs`), its people one of the clock (`people.rs`); what is mended is plain edits
  (`crates/server/src/street.rs`);
- `/deliver`: the lights come on street by street, and the first houses are mended before your eyes.

It answers the question that matters: does it feel alive? If it does not, the plan changes before a planet is made.

## After it, in order
1. The whole planet from the seed, seen from orbit and down to the street.
2. All districts with their stages, deliveries by unmanned ships, the map view.
3. People over the whole city, more to say, votes, flares.
4. Works that run on what is delivered; gifts of knowledge; the ending with its credits.
5. The hot side, the frozen side, the dry seas and what lies under the streets.
The way there (antimatter, the crater, the wreck, the trip between stars) is its own plan.

## Open, for the developer
- How the Indigenti look, and their star's name.
- Whether the endless sunset holds or they should have days and nights.
- What they give back.
- Whether any of the ruins hold danger.
