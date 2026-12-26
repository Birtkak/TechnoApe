---
name: server-and-bots
description: Run a dedicated technoape-server or script windowless technoape-bot players for multiplayer checks. Use for any multiplayer or protocol testing.
---

# Server and bots

- **Server:** `technoape-server listen=0.0.0.0:7777 planet= seed=` prints a JSON line every 5 s; it keeps
  `saves/server.sav` and carries on from it. Clients join with `connect=host[:7777]`.
- **Use bots, not a second window**, for multiplayer checks: two windows on one PC throttle each other (ADR 0006).
- **Bots:** `technoape-bot connect=host n=50 script="wait 1; dig 0.25 -0.5 0.25; block 0.25 -0.5 0.25; report"`.
  `script=-` reads commands live from stdin. Output: one JSON line per `report` or `block`.

| Group | Commands |
|---|---|
| Movement | `spawn`, `walk`, `wait`, `quit` |
| World | `dig`, `place`, `block`, `report`, `ping dx dy dz` (shows the others that block), `share dx dy dz <name>` (gives the others a waypoint there), `sharerow n <block>` (gives them a blueprint), `map n` (the map shows body `n` of `data/bodies.toml`, counted from 0, so the server works out its air) |
| Inventory | `slots`, `move a b n`, `drop a n`, `take dx dy dz k a n`, `put a dx dy dz k n`, `grab <item> a n` |
| Hands | `pick dx dy dz` (take a pick-up or cut a plant; ADR 0082), `hold k` (hotbar slot in hand), `strike dx dy dz` (strike it on a block, knapping; ADR 0110) |

Soak, record, replay and the ground report: see the gate-and-perf skill. Deploying: the deploy skill.

**Hunts for lost or doubled items** (ignored tests in `crates/server/src/tests/friends.rs`, the command stands above each): `friends_hunt`
(players at random in a camp, with drops, rejoins and loads), `crew_hunt` (one ship together) and `friends_over_tcp` (a real server process,
killed and stopped; `OLD=` starts the world with an older build). Run them after touching items, containers, seats, ships or the save.
