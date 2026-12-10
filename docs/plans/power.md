# Power, the list

What is to be built, from the developer's calls of 2026-12-09 (ADR 0414; the research and the numbers:
`docs/research/multiblocks-and-electricity.md`). Done in this order, a feature a branch, each merged when it works; a line is
ticked when it is in main. Parts 1 and 3 wait for nothing; part 4 needs 2 and 3; part 5 needs only today's cable. One session at
a time writes in the server and the engine's world, so the parts are not built side by side. Each part ends with its row in
`docs/perf-debt.md`, its keys in `docs/playing.md`, and the journal's entries it made wrong set right (part 6 names them).

## 1. Fuel by its energy
- [x] Every fuel row has an `energy` (J): its real heat of burning over the world's 300 (`HEAT_PACE` x `LIGHT`); the seconds an
      item go
- [x] A fire burns an item for its energy over the fire's power (`hrr`), in every furnace
- [ ] The times looked at in play by the developer: a log now burns 31 min in a campfire, 8 in a bloomery (it was 40 s in both)

## 2. Pipes (`networks.md` "Pipes")
- [x] A spike: the pipe network on the liquid's own link code, its cost a tick (`prototypes/pipe-links`): 10,000
  pipe blocks in use cost 1 % of a thread and lose no unit; every pipe block a node first, runs merged only if a
  profile asks. A pipe swells at the water's stiffness: a line of 100 is steady after about 80 s
- [x] The pipe block and its network: counted water from the pump to a boiler's bucket (ADR 0418)
- [x] A tank block that a pipe fills and empties: the `pressure tank`, a block of water on the line (ADR 0421)
- [x] Steam in pipes, at the temperature of its pressure, which cools and must drain (ADR 0425); physics only, no
  machine takes it yet
- [ ] A pipe's heat follows its air and lagging; hot water keeps its heat; a vent or valve lets steam out
- [x] A pipe over its pressure bursts: copper 16 bar, a tank 25 (ADR 0427)

## 3. Multiblocks in data
- [x] `data/multiblocks.toml`: a pattern in layers, a key, ports; its schema and tests (every piece a block, every formed block
      drops its placed piece, no formed block in two patterns, each pattern forms and comes apart in each turn) (ADR 0429)
- [x] The steel boiler's shape read from it: `engine::boiler` keeps only its pressure and its burst (ADR 0429)
- [x] The guide drawn from the pattern, so the steel boiler has one (ADR 0429)
- [x] The cells still missing shown as a ghost while a piece is held near a heart (ADR 0429)

## 4. The steel boiler
- [x] A pipe port, and a tank inside in place of the bucket (ADR 0430)
- [x] The water boiled follows the fire's heat; its steam goes to the air's water (ADR 0430)
- [x] Its window says which of its fire, its water and its demand holds it back (ADR 0430)
- [x] The generator piece in an axle port: 2500 W by wire (ADR 0434)

## 5. Wires (`networks.md` "Wires")
- [x] A spike: rings solved by the tree's one pass plus one unknown a ring, against relaxation (`prototypes/wire-rings`):
  exact (the dense node equations agree to 1e-9), a solve 20 to 60 us on 10,000 nodes up to 100 rings; the setup after
  an edit grows with the rings cubed (10 rings 0.3 ms, 100 rings 3 ms, 1000 rings 0.2 s), so a network solves at most 64
  rings and a loop cable past that carries nothing. Relaxation stops wrong by kilowatts: not used
- [x] Cable runs as a graph kept between edits; a flow a run; copper's loss; a dynamo asked for a share; the stores' charge saved (ADR 0438)
- [x] Thick cable and the bus bar beside today's thin cable (ADR 0439)
- [ ] A cable over its limit heats, smokes, melts and can set fire to what burns beside it
- [ ] Short supply: every machine slows alike and lamps dim
- [ ] A cable looked at reads its flow, its limit and its loss, in watts

## 6. The journal and the guides
- [ ] `steel-boiler`, `pipes-gauges-pumps`, `portable-boiler`, `copper-cable`, `electric-lamp`, `dynamo`; entries for pipes, the
      generator piece, the two new cables
- [ ] `copper-cable` and `wire-drawer` name the rubber the cable takes since ADR 0412 (wrong today, apart from this list)

## Open
The voltage behind the watts (240 V, never shown); how fast a cable heats and what its fire catches; whether
the portable boiler's bucket follows its fire's heat.
