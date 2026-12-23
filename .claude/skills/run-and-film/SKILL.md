---
name: run-and-film
description: Run the game headless or on screen, stand anywhere and look, film a filmstrip or GIF, check view baselines, refresh the developer's builds, or read F9 bug, crash and freeze reports. Use before running technoape.exe or showing the developer anything visual.
---

# Running, looking and filming

## A run
`target/release/technoape.exe key=value ...` runs off-screen unless `onscreen=1`, prints one JSON line
(frame times, RAM, VRAM, `budget_ok`, `spikes`; ADR 0004) and exits.

| Key | Meaning |
|---|---|
| `run=stand\|fly\|orbit\|edit\|sim\|fx\|impact\|play` | What to do. `fx` keeps `fx_n=` particles alive (ADR 0031); `impact` films F10's meteorite (ADR 0230). |
| `quick=1` | Quarter length: a smoke check in seconds. |
| `planet=6144\|12288\|768` | Columns per face edge: 4 km test planet, standard 8 km, small (ADR 0021). |
| `seed=`, `out=file.jsonl` | World seed; append results to a file. |
| `connect=host[:7777]` | Join a running server instead of the built-in one. |
| `save=file` / `save=0` | Other save file / keep none. Default: `run=play` keeps `saves/seed-<seed>-planet-<n>.sav` (ADR 0016). |

- **First load of a new seed + planet bakes the map** (`play` build: ~27 s for 4 km, ~65 s for 8 km, plus caves
  3 s / ~16 s), cached in `saves/bakes/`. Budget for it. `World::baked` is the map; `World::new` is the old noise
  land used by tests and pre-bake saves (ADR 0043, 0060).
- Play by hand: `run=play onscreen=1`. Keys, chat commands and the `acts=` script that plays them off-screen:
  `docs/playing.md` (ADR 0017). A new feature adds its keys and commands there.

## Looking at something
`run=stand at=x,y,z yaw=deg pitch=deg eye=m` plus any of:

- `time=s`: sky clock (0 = 9 am at spawn; a day is 1800 s; ADR 0022, 0041).
- `place=di:dj:dl:block,...`: put blocks around the stand point (`_` for a space).
- `fx=1`: effects outside `run=play` (ADR 0031); `fx_cap=` the pool (Particles setting few/normal/many).
- `fxedit=t:di:dj:dl:block,...`: edit cells at t seconds to film a break or place (`air` digs; `dig` is a
  survival dig by the crack rule, ADR 0094).
- `fxplay=name[:n]`: start a lasting effect or group (`fire`, `smoke`, ...) n times on the ground ahead.
- `model=name@state`: play a model's state (clip, effects, sound, light; ADR 0050).

## Filming (the evidence the developer sees)
- **Still/sequence:** `capture_ms=2500 sheet=out/x.png` writes a filmstrip (`capture_w=1280` for large frames).
  Read the sheet yourself.
- **Motion:** `gif=out/x.gif` on any run writes its last 30 s (480 px, 12 fps, ~10 MB). Film a feature with
  `run=play save=0 seconds=N acts=...`. Send the GIF to the developer; decode a few frames to check it yourself.
  Never judge motion from one screenshot.
- **View baselines:** `bash tools/views.sh` renders `tests/views/views.txt` and compares by number (cracks,
  pixels). After a deliberate visual change: look at `out/views/*.png`, then `bash tools/views.sh accept`.

## Live reload
`data/effects.toml` reloads live (`effects=file` for another; `bash tools/reload-check.sh` times all four kinds).
`data/blocks.toml`, `items.toml`, `creatures.toml`, `herds.toml` too (`python -I tools/live-check.py` times it).

## Builds for the developer
Both use the `play` profile (fast link). `--release` (fat LTO) is only for performance numbers.
- `bash tools/playtest.sh build` → `build/TechnoApe.exe`, after **every** runnable change.
- `bash tools/playtest.sh` → `playtest/TechnoApe.exe`, only when handing a version over to play-test.
Double-clicked with no arguments, the game opens the title menu in the repo folder (Singleplayer lists saves).

## Bug reports (read these first when asked about bugs)
- F9: `bugs/<UTC time>/` with `report.md` (its title says what it is about: Bug, Gameplay, Looks, Sound, Balance,
  Lag or Idea; the developer's words, a `run=stand` line for the same view, F3 state, chat), `screen.png`, and
  `world.sav` for Bug, Looks and Lag if there was a save.
- All of them, a line each, oldest first: `bugs/reports.md`. Read that first to work through a playtest.
- Panic: `bugs/<UTC time>-crash/crash.md`.
- Freeze (`watchdog=` seconds, ADR 0467): `bugs/<UTC time>-freeze-<loop>/freeze.md` with every thread's stack.
Fix a reported bug red-then-green: reproduce it in a test or headless run first.
