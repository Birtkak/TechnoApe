# Water power and impacts: one problem, and a plan

**Status: proposed 2026-12-07, not built** (but for the lava's depth, below). The water wheel and the impacts meet in
one place: the server's water budget.

## What was measured

**The lag of `bugs/2026-12-06_19-16-54`**, its `world.sav` run headless for 100 s with no player in it (play build, PC
shared, one run). The report blamed the GPU, on Callisto; the work was an old crater on **Terra**.

- Some 170,000 water nodes awake at the end and still rising. Ten seconds in, when 84,000 were, they were 28,000 of lava
  and 56,000 of water, all on Terra; most of them flowed faster than 12 cm/s, so nothing could settle.
- The budget (`WATER_BUDGET`, 60,000 node steps a tick) is one for the whole world. Past it, all water everywhere takes
  one step every fourth tick: 3,408 of some 3,800 steps were skipped, so **every river, dam and channel in the world ran
  at about a tenth of its speed**. The crater itself then takes ten times as long to come to rest.
- That one step costs 40 to 120 ms, so every fourth tick is a hitch. The budget's "about 7 ms" does not hold.

**A fresh strike** (`/meteor ahead 60 2500 60`, the 4 km planet, 100 s, play build, `slot.sh measure`, one run):

| Part | Cost |
|---|---|
| the strike's tick | 330 ms, 296 of it the strike itself |
| every tick after it, for the 90 s watched | 25-31 ms median of 50: water 14-18, gas 9-10; it does not fall off |
| the frame, standing at the pool | 35 ms; the screen pass 22.7 of it |

**The lava's depth (built):** lava was drawn as water is, writing no depth, so hidden sheets were shaded too and showed
through. With its depth laid first the screen pass went from 25.5 to 12.9 ms (a 40 s run of the same strike).

## The wheel today

`World::stream` reads the baked map's river: its flow and fall, through Manning's formula. It asks the simulated water
only whether there is any. So a dug channel, a dam, a sluice or a fall gives a wheel nothing, rain does not speed it up,
and the way the water runs does not matter. A player cannot build a better mill, only find a better river.

## The plan, in order

1. **The water budget by place.** Awake water is split into groups by tile. Groups near a player or a wheel are stepped
   first and at full rate; the rest share what is left in turn, each group slowed by itself. A group's borders with one
   at another rate have to keep the ledger exact: that is the hard part, and is spiked in `prototypes/` first.
   Test: a wheel's channel runs at full speed while a crater on the other side of the planet is awake.
2. **The melt laid at rest.** A strike knows its bowl and its melt's volume, so it knows the level the pool ends at. Lay it
   there, asleep, instead of pouring it as a heap that flows for minutes. Test: awake nodes a second after a strike.
3. **The wheel reads the water it stands in.**
   - Stored water: the flow through its column's links, across its axle, signed, so the wheel turns the way the water runs.
   - Untouched river: the map's flow as now, plus the rain's (`Liquids::reach_flow`), without waking anything.
   - Test: the same stretch of river gives the same torque read either way, within a few per cent.
4. **Falling water (overshot).** Water that comes in over the axle fills the paddles and its weight turns the wheel:
   power = density x g x flow x height, less a loss. At 9.81 m/s², 50 litres a second over a 2 m wheel is 980 W before
   losses; the crusher takes 150 W. So a small stream led to a drop beats a wheel dipped in a river, as it did in
   history, and the player gets there by digging.
5. **The wheel takes from the water what it gives the shaft,** so two wheels in one channel share it.
6. **The strike's dig on a worker** during its countdown, for the 296 ms tick. Then the gas step's 9 ms a tick.

Steps 1 and 2 come first because without them a good wheel stands in slow water whenever a crater is awake anywhere.

## Still unknown

- Whether a channel dug off a river keeps running for good. Dams, breaks and touched reaches are tested; a side channel
  is not. It is the first test of step 3.
- "Water goes crazy when displaced" and "cuts back a whole chunk": not reproduced. A lake breached in a test moved no
  level more than 0.7 cm a step. The slowed water above may be part of it; the hand-over between generated and stored
  water in the client's tiles is the other suspect.
