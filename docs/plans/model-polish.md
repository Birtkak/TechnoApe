# Model polish: what each placed model lacks (2026-12-10)

The developer, 2026-12-09: functional looks, world interaction, sounds and particles for the models. The bar:
a machine shows it works (fire, turning parts, a fill level); things react to the world (open, hold, join
neighbours, wind, heat, water); each has place, break, use and working sounds; each has particles.

How a model gets these today (no new code needed for any of them):
- **States** (ADR 0050) in its model file: `working` while it turns and burns (`lit`, `turning` with one),
  `placed` while near, `wind`, `vane`, `over fire` (ADR 0419). A state plays a clip, lasting effects at points,
  a held loop sound and a light. A clip's `event` list plays a one-shot sound or effect at a beat.
- **Place, break, step**: the block row's `sound` family in `data/sounds.toml` (`place.<it>`, `dig.<it>`,
  `step.<it>`). **Use** (open, shut): `swing` rows, `open.<swing>` / `close.<swing>`.

Columns: **Look** the working look (clip, fire, fill); **React** world interaction; **Sound** place/break
(family), use, loop; **Fx** particles. `-` lacks it, `n/a` has no use for it. Ranked by how often a player
meets it and how flat it feels; **Added** is this round's work.

| # | Model (rows) | Look | React | Sound: family / use / loop | Fx | Added |
|---|---|---|---|---|---|---|
| 1 | Wooden furniture and building: workbench, chest, chair, table, stool, bench, armchair, bookshelf, side table, barrel, wall shelf, tool rack, planter, open crate, signs, lamp post, bed (98 rows on `dirt`) | static | seat, lie, holds, signs | **dirt** (a wooden chair sounds like soil, leaves footprints) / - / n/a | - | `wood` family: dig, place, step |
| 2 | Wooden doors, gates, trapdoors, shutters, windows, ladders, fences, palisade | open/shut swap | opens, joins, climbs | **dirt** / open, close / n/a | n/a | `wood` family |
| 3 | Water wheel | turns | water drives it | dirt / n/a / **-** | **-** (no water off its paddles) | churn loop; spray off the paddles |
| 4 | Wooden shaft, upright shaft, conveyor | turns | joins, carries | dirt / n/a / **-** | - | wood family; creak loop |
| 5 | Crusher | turns | window, needs a shaft | dirt / ui / **-** | **-** | grind loop; grit dust |
| 6 | Sawmill | turns | window, needs a shaft | dirt / ui / **-** | **-** | saw loop; sawdust |
| 7 | Trip hammer | turns, strikes | window | metal / ui / strikes (events) | **-** | sparks at each strike |
| 8 | Gearbox, step gear, flywheel, clutch, driven rail | turn | joins, clutch opens | metal / clutch's / **-** | n/a | gear whir loop |
| 9 | Pump | rod strokes | moves water | metal / n/a / **-** | - | chug loop |
| 10 | Dynamo | turns | makes power | metal / n/a / **-** | - | hum loop |
| 11 | Vacuum pump | turns | window | metal / ui / **-** | - | chug loop (as the pump) |
| 12 | Wire drawer | turns | window | dirt / ui / **-** | - | wood family; whir loop |
| 13 | Bellows | folds | blows the furnace | dirt / n/a / puff (event) | - | wood family |
| 14 | Steam digger | turns | digs | metal / n/a / loop | **-** | steam over it |
| 15 | Lantern, hanging lantern | static | hangs | stone / n/a / n/a | **-** (a candle and a sconce burn, a lantern not) | a wick's flame behind the panes (`placed`) |
| 16 | Campfire, bloomery, blast furnace, portable and steel boiler | fire, smoke, light, heat glow | lit, heat | stone, metal / ui / burn | fire, smoke, steam | - (complete) |
| 17 | Torch, coal torch, candle, sconce, chandelier | flame | out under water | dirt, stone / n/a / - | flame | torches: wood family |
| 18 | Banner, flag, curtain, awning, bunting | sway (wind) | wind | grass / curtain's / - | n/a | - (wind: another agent) |
| 19 | Weathervane, wind chimes, vent fan, gauge, pendulum clock | turn, sway, tick | wind | stone, dirt / n/a / chimes, tick | n/a | clock: wood family |
| 20 | Chimney cap, chimney | smoke over fire | over fire | stone / n/a / n/a | smoke | - |
| 21 | Copper pipe, pressure tank | static | pipes' water and steam (ADR 0418) | metal / n/a / **-** | **-** | - (no fill state yet: needs the pipes' told fill driving a state, code) |
| 22 | Boiler wall, valve, axle, firebox, safety valve | whistle, blow-off | pressure | metal / n/a / whistle | steam | - (complete) |
| 23 | Electric lamp, copper cable | lit glow | power | glass, metal / n/a / - | glow | - |
| 24 | Crucible | static, drawn in the fire | sits in a furnace | stone / n/a / n/a | n/a | - |
| 25 | Rails, curves, slopes | static | carts | metal / n/a / cart clack | n/a | - |
| 26 | Iron doors, hatch, bars, railings, ladder | open/shut swap | opens, joins | metal / iron / n/a | n/a | - (complete) |
| 27 | Crops, saplings | grow by stages | seasons, frost | grass / n/a / n/a | n/a | - (no wind sway: needs a clip each) |
| 28 | Catwalk, hazard plate, stone wall, flower pot, display stand, glass pane | static | holds, joins | stone, glass / n/a / n/a | n/a | - |
| 29 | Rug, bed, bedroll, fireplace, BlockCutter | - | - | - | - | other agents' |

## Left on the list

- Pipes and the tank: a fill or steam look from the pipes' told fill (ADR 0418), a general state driven by it.
- A chest's lid: a clip and an `open` state while its window is open (needs the open window told, code).
- Cloth (banners, curtains, rug) and plants take `grass`; a `cloth` family would suit them.
- Saplings and crops sway in the wind (a `wind` clip each).
- The loops are mono, the nearest machine's loudness only (models.rs shortcut): a room of machines sounds as one.
