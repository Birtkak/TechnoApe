# Impacts and the water budget: what was measured, and a plan

**Status 2026-12-07: the lava's depth and step 1 built, the rest proposed.** Impacts and all other
water meet in one place: the server's water budget.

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

## The plan, in order

The water wheel's part of this plan was dropped on 2026-12-07: the developer went for the portable boiler (ADR 0384).

1. **The melt laid at rest** (the developer's yes, 2026-12-07; **built**, ADR 0390). A strike knows its bowl and its melt's
   volume, so it knows the level the pool ends at: it is laid there, asleep, instead of as a heap that flows for minutes.
   The numbers: `docs/perf-debt.md`, "A strike's melt laid at rest".
2. **The water budget by place** (proposed). Awake water far from every player waits or shares what is left, so a crater on
   the other side of a planet no longer slows the river in front of one. Borders between groups at different rates have
   to keep the ledger exact: that is the hard part, and is spiked in `prototypes/` first.
3. **The strike's dig on a worker** during its countdown, for the 296 ms tick. Then the gas step's 9 ms a tick.

## Still unknown

- "Water goes crazy when displaced" and "cuts back a whole chunk": not reproduced. A lake breached in a test moved no
  level more than 0.7 cm a step. The slowed water above may be part of it; the hand-over between generated and stored
  water in the client's tiles is the other suspect.
- Water over a cliff "looks like weird layers on the block faces" (the developer, 2026-12-07): not looked into.
