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

## Choices to look at

- The numbers are real machines' quarters and thirds, but a rod an hour is far faster than life: uranium should be a supply line, not a chore done once.
- A reactor that melts down was left out: losing a base while asleep is no fun on a shared server.
- Generators need no wind-up by hand and no spark, unlike the bloomery: at this age lighting fires is behind the player.
