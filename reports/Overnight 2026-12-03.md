# Overnight 2026-12-02 → 03

What was merged into main and is in `build/TechnoApe.exe`, what to try, and what is still open. Newest last.

## Merged
`build/TechnoApe.exe` is at 2189f01b (03:00). Main passes engine 984, client 414 and server 335.

- **Step 4b: a planet breaks** (0e5c5092, ADR 0362, save v26). A strike past the binding energy breaks Terra:
  - the biggest piece stays Terra;
  - the pieces carry their land and orbit each other;
  - the break lands 3 s after the strike;
  - p99 is 22.8 ms with about 150 pieces, limited by the GPU.
- **The heat gun's four limits** (7ba661e9, ADR 0361 amended):
  - the heat map is saved;
  - each material has its own heat values, from `data/thermal.toml`;
  - melting ore yields its metal;
  - heat crosses face edges.
- **Luna: radiation, shelter and solar storms** (f025e5ed, ADR 0364).
  - Dose is a vital in mSv, shown on the HUD beside the core sign.
  - Rock overhead shields by its mass; Terra's air and magnetic field make Terra safe.
  - A solar storm comes every 10 game days, with a chat warning and a countdown.
- **World and renderer bug fixes** (0c12acfe):
  - two fragments made on one spot no longer fly apart at absurd speed;
  - sleeping with fragments no longer stalls frames;
  - the moon, sun and dig outline pick the right body past 256 bodies;
  - a free Terra's gravity counts its own fall.
- **Luna: lit rims, the first solar power, her own resources** (a932478d, ADR 0365):
  - polar cells lit 80 % of the year or more are their own ground kind, `lit rim`;
  - solar panel, solar tracker, electric flywheel, electric lamp and copper cable, which work when they touch;
  - merrillite gives rare earths, thorium oxide and magnets;
  - mare regolith gives helium-3.
- **Luna: water, air and the suit** (39a61f70, ADR 0366):
  - polar ice that turns to vapour in sunlight and keeps in shadow;
  - tanks and an electrolyser;
  - four oxygen routes at their real energy cost;
  - a suit (chest slot) with a 20 min oxygen tank and a heater battery, shown in a HUD pane.
- **Faster world creation** (cf42a6da). The 4 km world bakes in 30.5 s instead of 36.4 s, the 8 km one in 82.4 s instead of 93.0 s, and every map is byte for byte the same.
  - The climate's year got faster in six fused passes; erosion's work now runs on all cores.
  - Open: the life stage got slower (0.8 -> 1.2 s), not yet explained.
- **Recipe fix** (34da16af): the electric flywheel now needs a copper ingot in its centre. Its grid matched the empty tank's, which broke loading the recipes on main for about two hours.
- **Server and wire bug fixes** (fa51342e, ADR 0367):
  - a forged strike no longer crashes the server;
  - `/time` far ahead no longer breaks saves;
  - six heat-gun bugs fixed;
  - saves are checked the way the wire is;
  - the network carries a protocol version, so a client and a server of different versions now say "update" instead of misreading each other.
- **Small far pieces drawn cheaply** (eefbd7ab, ADR 0368). After a break, frame p50 went from 18.5 to 12.1 ms and p99 from 20.7 to 13.4 ms. A piece under 90 px is one small mesh, and the eclipse test skips bodies clearly off the line to the sun. `pieces=0` draws them the old way, to compare.
- **The lava-pool stall** (2189f01b). After a `/meteor` strike, the once-a-second lava cooling went from about 425 ms to 53 ms (that second's tick from 340-570 ms to 115-225 ms). The client re-meshes neighbouring water only when their shared edge changed.
- **Second bug hunt fixes** (a5368bf2):
  - sealed rooms' air hears dug and placed blocks;
  - fuel furnaces need oxygen (a campfire uses 20 kW worth, a bloomery 75 kW; no campfire on Luna; a walled-in furnace breathes through its chimney);
  - solar power under time warp credits the whole night;
  - the radiation HUD clears in creative;
  - panels are shaded by blocks and water.

- **Bake round 2** (58d5fa41): the 8 km planet bakes in 73.7 s instead of 82.1 (the 4 km about 29 s instead of 30.4); gentle rise, water on land, soil and biomes are 3-6x faster. Every map is the same bytes.

- **Planet pieces' physics, faster and safer** (b9596abf, ADR 0358 amended): pieces find their neighbours by a sweep and rest on their cut faces, not on spheres. Under a sleep warp a step's work is capped so the tick cannot stall; at the normal clock nothing is capped.

- **Renderer after a break, round 2** (eeba08a7): each body loops only the bodies that can shade it, and the sky only the far points in view. The G-buffer pass on the destroyer run goes from about 7.2 to 4.8 ms; the frame p99 is still over budget (10.8-13.5 ms against 8.3). A reflection of a piece now shows the shadow it is in, and a player in orbit is shaded by every body.

- **Liquids, round 2** (0d6c9083): the liquids' heat and the ice thaw are stepped a share each tick, and fire round lava asks the air only about cells that can catch. On the 70 s meteorite run the server's once-a-second tick goes from 137 to 73 ms (median), and its p99 from 162 to 104 ms. Water and gas, about 20 ms each, are next.

- **Renderer, round 3** (4ec76728): a broken planet's pieces draw their depth first, so land behind them isn't lit for nothing. G-buffer about 5.3 -> 4.9 ms on the meteorite run, frame p99 12.8-15.5 -> 11.1-13.3 ms (noisy; still over 8.3). Places high over a planet keep the sun past the day/night line, fading smoothly with height; the ground looks as before.

- **Third bug hunt's fixes** (765871a9): a broken Mars or Callisto keeps its hole after a restart; its pieces are cut from its real map (loaded off the frame thread, pieces cut again when it lands), so a joining player sees the server's pieces; a second break leaves the first one's hole out; a bad save's break is dropped instead of crashing. Two fresh reviews, every finding fixed.
- **Bake round 3** (a39168f1): fine erosion floods big landmasses in tiles on all threads. The 4 km planet bakes in 26.5 s instead of 28.6, the 8 km in 66.0 instead of 73.6; every map is the same bytes. The review's worry (water levels near the cube's corners) was checked by a test: the grid's neighbours are two-way everywhere.

- **Renderer, round 4** (87d9253f): far sea drawn on a coarser grid. Screen stage during a break 3.42 -> 1.84 ms, frame p99 12.6 -> 9.0 ms on the destroyer run (budget 8.3).
- **Planet pieces' pose** (c90ff12c): the felt-temperature rays read only their own body's grid. Client pose p50 2.11 -> 1.34 ms.

build/ is at c90ff12c (the last merge; engine 1005, server 347, client 421, bot 21 pass on main).

## Running
- Nothing running: all agents stopped at 08:30 (tokens). Left on branches, unmerged: `liquids3` (water and gas, modest: gas rest 1.4 -> 0.7 ms; not reviewed) and `bake4-climate-wip` (the air model's carry 608 -> 365 us a step; map md5s not checked yet). Their ideas are in docs/perf-debt.md.
- **Bug seen in the GIFs (08:45):** after the destroyer, Terra seen from 6-25 km still draws as a whole ball: the pieces fly off but no hole shows, even with the camera over the impact (out/gif/fracture-hole.gif). Likely the far view of Terra ignores its removed cells. A grey column also rises from the impact in the first seconds. Not looked into yet.

## Queued
1. Faster world creation after the climate: ground water, the air's year, the other bodies' bakes.
2. Optimisation:
   - the 4b follow-ups: a cheaper free step, contact against real shapes, cell cones, impostors for small pieces;
   - then the rows in perf-debt.md.

## To try in the morning
- Light a campfire on Luna: it should refuse, with "too little oxygen" in chat.
- On Luna, wear the suit and watch the O2 and BAT pane. Refill the suit from an oxygen tank in hand. Mine polar ice in the shadow, then carry it into the sun.
- On Luna, `/give` yourself a solar panel, an electric flywheel and an electric lamp. Place them touching in the sun and watch the lamp light. `report=1` on the server lists the lit rims.
- Go to Luna with `/goto` and watch the dose rate on the HUD in the open, then dig down 5 m and watch it fall. To reach a storm, use `/time set` in creative.
- Break Mars with `/meteor`, quit and reload: the hole should still be there (T1).
- Break Terra: F10 meteor or `/meteor` at full energy (see docs/playing.md). Watch the pieces drift apart; stand on one.

## Taste defaults to check
- **Glass shades solar panels fully** (S16): no block row says how much light it lets through, so glass, leaves and plants block the sun like any solid block. That rules out a greenhouse roof over panels. A light-transmission value per block would fix it.
- **Water boiled off another body's scar** (S14) is no longer taken off Terra's sea. It now sits in no water ledger, only in the near gas. Whether fragments of Terra should share Terra's sea account is open.
- **Fire furnaces need oxygen** (S11): no campfire or bloomery on Luna without air. A walled-in furnace breathes through its chimney. The electrolyser is exempt because it is really electric.
- **The suit:** 20 min of oxygen, and a battery that lasts about an hour of the lunar night. The electrolyser burns fuel; its electrical energy is only booked, not drawn, until it is wired to the solar power.
- **Radiation:** 100 times the real lunar rate (140 mSv a day in the open), storms 50 times stronger, 10 % of the dose healed a game day. Standing in the open on Luna for about 13 game days brings on sickness.
- **Electricity on Luna before the generator** (Luna C): solar panels, storage, a lamp and cable work as their own small network. The roadmap puts the generator and wires first, as one shared network logic (networks.md, ADR 0303). The solar network is marked as interim and will be replaced by the shared graph. If you would rather keep electricity until the generator, it can be put behind a setting or taken out.
(filled in as things merge)
