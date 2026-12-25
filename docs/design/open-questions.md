# Open questions: what is decided, what is still the developer's to call

- **Status:** living list, 2026-11-10; brought up to date 2026-11-16, 2026-11-30 and 2026-12-23 (the last section). It gathers the open taste calls from
  `vision.md`, `progression.md` and `worldgen.md` in one place, with the options and a recommendation for
  each. The calls made on 2026-11-10 are recorded in ADR 0027 (its corners call is superseded by ADR 0136);
  the story is in `lore.md`.

## Decided 2026-11-10 (ADR 0027)

| Question | The call | What follows |
|---|---|---|
| Luna's size | **about 1 km in radius** (a quarter of Terra, the real proportion) | N = 3072 gives 1,061 m: 14 km² of surface, 40 billion blocks. It must orbit farther out or it fills the sky: *proposal* 30 km away, 4° across. The orbit's distance and so its look are still to tune by eye. |
| How the ape learns | **by doing and seeing**; nothing is locked | a journal that fills in from what happens in the world; no research tree |
| What lives on Terra | **animals and hostile creatures** | hunting, herding and farming; and defence and weapons become part of the game |
| ~~The 8 cube corners~~ | ~~something made~~ | **dropped 2026-11-16 (ADR 0136):** the corners are ordinary ground. Where the swarm's work stands is open (`lore.md`). |

## Opened by those calls

### What the hostile creatures are
The call makes danger a part of the game beside cold, night and hunger. Still open:
1. **Wild predators only, made bolder:** packs at night, things in caves and deep water. No new lore.
2. **Decided 2026-11-16:** something tied to the Indigenti's swarm, kept in the crater (`lore.md`). The text below is the earlier proposal: pieces of the swarm that did not
   destroy themselves and rewrote their code, deep in the crater. One story explains the creatures and the monument; the threat grows as the ape
   digs deeper and reaches farther, so it scales with the tiers and has a reason to care about factories
   (noise, smoke, power).
3. **Raiders:** other apes or troops. Needs believable AI (the AI troop was dropped, ADR 0303).

Also open: do they attack bases (walls, traps and turrets become content) or only apes; do they exist on
Luna; how much of an evening is fighting against building (*recommended:* a pressure you can design
away, as every need is, not a second game).

### Where the swarm's work stands
Answered 2026-11-16 (`lore.md`): one **crater from the surface to the real core** and one **huge monolith**,
both visible from orbit, and the empty swarm ship in orbit. The monolith is built (2026-12-23): some
2 to 3 km from the spawn, and nothing digs or enters it. The crater is not built. The crater to the core needs deeper
shells than the grid has today (`lore.md`, "What it needs from the engine").

### Luna at 1 km
- Its orbit's distance (30 km *proposed*), and with it how wide a total eclipse's band is on Terra.
- Its gravity (today "lunar" by data), its day, and whether the trip in the `orbit` benchmark keeps its
  length.
- `ore-budget.md` and `worldgen.md` now have room for maria, crater fields and real mining there.

## Still open, with a recommendation each

| Question | Options | Recommended |
|---|---|---|
| **How hands craft** | in the world (place things, strike, pour) / a crafting grid in the inventory / both by age | in the world through the stone age, a workbench surface after; no grid. It is the same rule as learning by seeing. |
| **How fast needs drain** | per day (drink twice, eat once) / faster / slower | hunger alone since 2026-11-30 (thirst folded into food); tuned in the first playtest |
| ~~The AI troop~~ | | **decided 2026-11-30 (ADR 0303): never in the finished game;** bots are for play-testing |
| **The fuels' rules** | the exotic resource is now a ladder: chemical, fusion, antimatter (`lore.md`) | antimatter must be held by powered containment and destroys its facility when the power fails; the raw material off the planet becomes the collider's superconductor and magnet stuff |
| **How hard pollution and radiation punish** | permanent damage / slow natural recovery | recovery, slow alone and fast with a cleanup factory (progression's proposal) |
| ~~What comes after Luna~~ (ADR 0301) | | **answered 2026-12-22:** the planets, robots, the space elevator, then a Dyson swarm (`progression.md`) |

## Opened 2026-11-11 by `items.md`, `needs.md` and `journal.md`

| Question | Options | Recommended |
|---|---|---|
| **What the food groups do** (the four groups are decided) | reward variety only / also punish a group long missed | reward only (`needs.md`): dairy cannot exist in the first hours |

Decided the same day (ADR 0047): the ape carries in the hotbar's 9 slots and rows earned by packs; death
drops a pile and a waypoint where the ape died, and it wakes at its sleeping place with full needs; the
first night in the open hurts and does not kill; each ape has its own journal; a dug block falls to the
ground and is walked over; a worn-out tool leaves nothing; food has four groups (protein, vegetables and
fruit, dairy, carbohydrates); a known journal entry is exact.

## Taste calls waiting inside the world generation plan
From `worldgen.md`:
~~relief (how high, how deep)~~ decided 2026-11-11: ranges to 120 m, seas to 60 m, plains raised (median
land 20 m on seed 1), and the bake's file size matters less than its speed; how deep the ground goes; the
~~look of the default Terra~~ decided 2026-11-11: seed 5 of the sheet of 12 in
`prototypes/world-bake/images/` (the engine's default seed moves to it in W2); the wait when a
world is made (Terra bakes in about 18 s, the huge planet in about 105 s: is that fine?); the tilt and how strong seasons are; ~~the biome list~~ decided 2026-11-11, the design's 15 (ADR 0042), each biome's look still open; Luna's
ice; how much the player is told (map, compass, rock names).

## Decided 2026-11-30
Recorded in ADR 0301 to 0303 and in the design documents named.

| Question | The call |
|---|---|
| The ages | four: Steam, Electric, Compute, Space; no hours per age (ADR 0482); after Luna open (`progression.md`) |
| Megaprojects | removed; decided per milestone |
| Electricity | one logic, no voltage tiers (`networks.md`) |
| Fine cells and chiselling | dropped; the built chips and loose blocks stay |
| The journal | every entry readable from the start (ADR 0302) |
| Thirst | drinking is folded into food; the water pouch is removed, buckets stay |
| Clothing | keeps its four slots |
| The world's clocks | a 25-minute day, a year of six months of six days, plants faster than the calendar (`reactive-world.md`) |
| The planet's size | 4 km is the default again; 8 km stays offered |
| A world that reacts | the sea rises with its water, waterfalls on rivers, burning warms the planet and makes smog, a body's mass is counted (`reactive-world.md`) |
| Finding ore | the pan, the prospecting pickaxe, the core drill and its 3D survey; the hammer becomes the build hammer (`prospecting.md`, `core-drill.md`) |
| Surveys | shared by everyone on a server for now; parties later |
| Old worlds | while in development an old generation may be dropped |

## Open on 2026-11-30
- Luna's look once she is brought in to a 6-day month (three times as wide): to confirm on a film.
- The plants' numbers (a crop in one game day, wild plants back after three) and how often a volcano erupts
  (once or twice a year): proposals, tuned by playing.
- The telescope's design.
- Whether the dig's chips and the falling loose blocks, built before fine cells were dropped, stay as they are.
- What the hostile creatures are: still waiting on the story.

## Open on 2026-12-23
The space age was built in one night from the developer's asks; these choices in it were Claude's, for the developer to judge by playing:
- **The sink before the Dyson swarm:** a space elevator, about 99,000 steel ingots on a new world's Terra (ADR 0577; 43,000 was the 4 km planet's). Is it the right one, and the right size?
- **Trip times** not in the developer's table: Venus 15 minutes on kerosene, 6 on fusion; Mercury on fusion alone, 10 (ADR 0572).
- **A kerosene ship can land on Venus and not leave.** The autopilot warns and flies. Refuse the trip, or leave the choice?
- **The Lunar Armour's flight:** 10 minutes on 64 helium-3, 10 m/s, up to 400 m (ADR 0561).
- **The order:** robots only after the fusion engine and Mercury; fusion is the dearest part of the space path (ADR 0564).
- **What makes antimatter:** the developer is working it out (2026-12-23); not the Dyson swarm by default.

Decided 2026-12-23: ships refuel at the space station (built, ADR 0588), and space gets its dangers (solar storms, meteor hits, hull
leaks; built, ADR 0610).
