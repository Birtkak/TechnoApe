# Rocket parts: from the Electric age to the first launch

The chain between the chip fab and the first rocket, about hours 10 to 20 of play. Built on the night of
2026-12-22 ([draft] in `docs/decisions/items-and-crafting.md`). The ship itself (blocks, flight) is another job:
this one ends at the parts it is made of.

## The idea

1. **The first of each machine is cheap and made by hand.** A hydraulic press is about 45 ingots, a machining centre
   about 83, half of that its Compute Box.
2. **The parts are many, so a factory pays off.** One engine core stands on about 410 made parts, a small one-engine
   rocket on about 2,600 parts and 1,430 ingots. By hand and one machine at a time that is over an hour of machine time.
3. **Batch machines are how it scales.** They take 8 to 32 at once, fast, for a lot of power, and are fed by belt.

## Machines (blocks 2400-2499)

| Machine | Power | What it does |
|---|---|---|
| hydraulic press | 8 kW | plates, 8 at a time (six metals and duralumin), seals, empty canisters |
| extruder | 6 kW | duralumin tube, copper and aluminium wire, 16 at a time |
| ball mill | 9 kW | 12 rubble to 16 crushed ore in 10 s |
| flotation cell | 5 kW | washes 16 crushed ore at a time |
| induction furnace (3x3x2) | 60 kW | melts batches of 32 ingots, and the duralumin alloy |
| machining centre | 9 kW | turbine blades, impellers, injector plates; gears and bearings in batches |
| autoclave | 6 kW | composite panels, heat tiles |
| cryocooler | 9 kW | liquid oxygen from the air, in canisters |
| industrial assembler | 8 kW | an assembler at four times the speed |
| rocket works (5x5x3) | 60 kW | combustion chambers, nozzles, engine cores, heat shield panels, landing struts |

Tank sections and hull panels are welded in the arc welder.

## Parts

- Materials: graphite, duralumin billet, duralumin plate, duralumin tube, carbon fibre, composite panel, heat tile, seal.
- Engine: turbine blade, turbine wheel, impeller, injector plate, propellant valve, turbopump, combustion chamber,
  engine nozzle, **engine core**.
- Ship: **tank section**, **hull panel**, **heat shield panel**, **landing strut**.
- Cockpit: gyroscope, actuator, wiring harness, **guidance unit**, **life support unit**.
- Fuel: kerosene, empty canister, liquid oxygen canister, **propellant canister** (kerosene and oxygen, stacks to 16).

Bold parts are what ship blocks and satellites should ask for.

## What it costs (ingots and other raw items)

| Item | Raw | Made parts |
|---|---|---|
| hydraulic press | 45 | 73 |
| Compute Box (was about 7) | 38 | 62 |
| industrial assembler | 72 | 115 |
| rocket works, whole | 448 | 798 |
| engine core | 383 | 413 |
| tank section | 18 | 43 |
| guidance unit | 87 | 158 |
| life support unit | 81 | 130 |
| hull panel | 5 | 9 |
| propellant canister | 3 | 8 |
| a small rocket: 1 engine, 24 tank sections, 10 hull panels, 4 struts, 4 heat shields, cockpit parts | 1,434 | 2,593 |

## After Luna: the fusion engine

Luna's titanium and rare earths make the next engine: **fusion engine core**, of two fusion drive cores, a magnetic nozzle (16 field
coils, 64 titanium plates, 32 graphite) and eight plasma injectors, in the rocket works. About 480 raw items and 970 made parts, against
383 and 413 for the kerosene engine core. (Since ADR 0564, counted by the cheapest way: some 850 raw against 230.) It burns fusion cells. (Since 2026-12-24, the developer's call: eight drive cores, two nozzles and sixteen injectors, half of that since 2026-12-25, some 1,900 raw things of Luna, Mercury and Callisto; items-and-crafting.md, "A factory on every world".) The **radiator panel** is for ships that make heat in space.

## Choices to look at in the morning

- The Compute Box costs five times what it did: fewer wafers a boule (16), fewer chips a wafer (4), more memory chips.
- The engine burns kerosene and liquid oxygen. Kerosene comes from the refinery alone (the developer, 2026-12-23: oil is on the main path).
- Propellant travels as canisters, so belts and chutes carry it. A pipe fed launch pad can come later.
- The alloy is called a "duralumin billet": every item called an ingot must also exist as a molten liquid.
- The journal has a fourth age, "compute", with 15 pages.

## Not done

- As of 2026-12-23 nobody is known to have looked at each of the machines in the game.
- The times and power are first guesses. Nothing was played through.
- (Done since: the `fusion ship engine` takes the fusion engine core and the radiator panels, ADR 0572.)
