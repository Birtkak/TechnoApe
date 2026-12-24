# From Electric to Space: the gaps, and what fills them

Started on the night of 2026-12-22 ([draft]). The rocket's own parts are `rocket-parts.md`; this is the rest of the stretch: power, ore,
moving goods, a factory that runs itself, gear and the journal's guidance. Blocks 3000-3099.

## The gaps, largest first

1. **Power stopped at 15 kW** (a steam boiler's turbine), while the smelter wants 100 kW and the rocket works 60 kW.
2. **One mining drill digs one line**, and a rocket stands on 1,430 ingots.
3. **Goods only fall**: chutes and belts go down or level, and a chest holds a few hundred.
4. **Nothing decides for itself**: a machine runs until its power is cut by hand.
5. **Pitchblende and diamond had no use**, though the world makes both.
6. The journal said nothing about any of it.

## Step 1: big power (built)

| Machine | Gives | Of |
|---|---|---|
| diesel generator | 40 kW | diesel, naphtha or kerosene (160 kW of heat) |
| steam plant, 4 x 3 x 3, 35 plant casings | 250 kW | anything that burns (1 MW) |
| uranium reactor, 5 x 5 x 4, 99 reactor casings | 1.5 MW | uranium rods, one an hour (5 MW) |
| radioisotope generator | 500 W, always | plutonium |
| battery rack | 17 kWh, 24 kW | six lead-acid batteries |
| busway | carries 300 kW | aluminium |
| grid transformer | carries 2 MW, steps to 11 kV | |

- **A generator burns what its network asks for**, starts itself, and ticks over at a tenth. No throttle to set.
- **Uranium** (the thorium and fusion reactors are Luna's, 100 kW and 2 MW; this is the big one Terra can build): pitchblende rubble, crusher, chemical reactor with acid (yellowcake), centrifuge (one enriched to seven depleted), electric
  furnace at 1450 C (pellets), four pellets a rod. A spent rod gives some yellowcake and one plutonium back.
- **The reactor needs a cooling loop** as the arc furnace does, and radiates from its front (16 mSv/s at 1 m; a metre of rock cuts it to a hundredth).
  It never explodes: too hot, it slows and stops. Its casing is lead and steel, so it is also the shield.

## Step 2: digging, lifting, storing, deciding (built)

| Block | What it does |
|---|---|
| quarry, 40 kW | a pit ahead of it, 9 x 9 and 48 deep, six blocks of stone a second (a mining drill: one in 2.5 s) |
| tunnel borer, 30 kW | a tunnel ahead of it, 3 x 3 and 64 long, four blocks a second |
| bucket elevator, 1 kW a shaft | stacked, lifts ten things a second to its top; a belt runs into any cell and out of the top one |
| silo | 8192 of one thing, shown on its lid |
| automatic switch | a wire that opens when the chest, silo or machine at its back is full and closes at half; on a battery, closes at 20 % and opens at 90 % |

- **Industrial diamonds** come from graphite and a nickel ingot in the hydraulic press, or a deep diamond crushed. Three make a diamond drill bit.
- **The automatic switch has a page** (since the simple signals, [draft]): what it counts, and the machines and belts it is linked to, which stand still while it is open. It first had none.

## Step 3: gear (built)

| Thing | What it does |
|---|---|
| diamond drill | mines four times as fast as a steel pick, 10,000 blocks; steel's grade |
| heavy battery pack | 3 MJ, ten battery packs |
| composite armour, four pieces | takes 69 % off (steel 55 %), and is warm |

The journal leads there: aluminium says what gives its 100 kW, the assembler names the elevator and the silo,
uranium leads to the borer, which names the drill, and composites names the armour.

## Step 4: ore trains (built)

| Block | What it does |
|---|---|
| electric rail, 200 W | pulls a cart to 14 m/s with no shaft; with its power off it brakes |
| station rail, 200 W | holds an ore cart until nothing went in or out for 5 s, then sends it the way it points; a ridden cart waits for forward |

Two stations that point at each other, a belt or chute over the one and a chute under the other, make a line that runs by itself.

## Choices to look at

- A station goes by "nothing moved for 5 s", so a cart at an empty mine leaves empty rather than wait for ever.

- The quarry keeps the plain rock it digs. A sorter picks the ore out; throwing the rock away by itself was left out, as it makes mass vanish.
- The deep mantle rock and the core stay closed to all of it: core mining is a late megaproject (ADR 0284).

- The numbers are real machines' quarters and thirds, but a rod an hour is far faster than life: uranium should be a supply line, not a chore done once.
- A reactor that melts down was left out: losing a base while asleep is no fun on a shared server.
- Generators need no wind-up by hand and no spark, unlike the bloomery: at this age lighting fires is behind the player.
