# CLAUDE.md – TechnoApe

<!-- Maintainers: this file loads into every session. Keep it under ~120 short lines.
     Command references live in .claude/skills/*, key bindings in docs/playing.md,
     the history behind a rule in its ADR. HTML comments like this one are not sent to Claude. -->

First-person survival and automation game on small spherical planets of 1 m blocks, with a seamless climb
to orbit and on to Luna and the planets. Own engine (Pillars of Simulation Engine), Rust + wgpu. Multiplayer from day one:
a dedicated Linux server on the home server over Tailscale; singleplayer is a local server.
Solo developer: Claude does most implementation; the developer steers, plays and decides.

An earlier flat-world game was deleted (2026-11-09). Ignore it: do not look for it or restore it from git
history unless the developer asks.

## Where things are

- Map of all the docs: `docs/README.md`.
- Ground truth: `docs/design/vision.md`. What the code must do (feel, expandability, performance, testing):
  `docs/design/fundamentals.md`. The ages: `docs/design/progression.md`.
- Decisions: `docs/decisions/*.md` (what holds today; start with `vision-and-scope.md`).
  "ADR NNNN" anywhere → look it up in `docs/decisions/INDEX.md`. Old records: `docs/decisions/archive/`.
- Plan: `docs/plans/roadmap.md`. Perf debt: `docs/perf-debt.md`. Keys and chat commands: `docs/playing.md`.
- Prototype results: `prototypes/README.md` (the index), then `prototypes/*/README.md`.

## Working principles

1. **Foundation over speed.** Spike alternatives in `prototypes/` and measure before committing.
2. **The design doc wins over code** when they disagree; fix one of them explicitly.
3. **Ask the developer only for taste, scope and direction.** Routine technical calls: pick a sensible
   default and record it.
4. **Record decisions in the topic documents, not new files.** A choice that is hard to undo or was the
   developer's call (taste, scope, an on-disk or wire format, a library, a rule of the world) becomes a dated
   entry under its topic in `docs/decisions/`, in the form of `0000-adr-template.md`, numbered at merge so code
   can cite it. Add its line to `INDEX.md`; move what it replaces to the topic's "No longer holds".
   Every other choice goes in the commit body.
5. **Red, then green.** For a bug (F9 reports too) or new logic, write the test first and watch it fail for
   the right reason, then make it pass. An optimisation keeps the slow path as its test's reference.
6. **Bring evidence, not claims.** Before asking the developer to look, run a check: `cargo test` for logic,
   a headless run for behaviour and numbers, a filmstrip or GIF for visuals. Never judge motion from one
   screenshot.
7. **Data-driven content:** items, recipes, machines, materials and biomes are data files with a schema and tests.
8. **Server-authoritative:** simulation separate from presentation, deterministic from the seed, deltas on the wire.
9. **Never stall the frame thread.** Streaming, meshing, simulation and saving run on workers; the frame
   thread swaps finished work in under a per-frame budget. Every system ships with a benchmark.
10. **Budget:** dev PC, default settings: p99 frame ≤ 12.5 ms (80 fps), no frame > 16.7 ms after load, RAM ≤ 8 GB,
    VRAM ≤ 6 GB. Always pick the discrete GPU and log it.
11. **Current focus (since 2026-12-22): the space age the developer asked for,** seen working in the game, judged and balanced
    (`docs/plans/roadmap.md`). That ended ADR 0463's stop on new content; speed and stability go on in batches (principle 12).
12. **Features first, speed in batches.** While building a feature, don't optimise it: get look and behaviour
    right, measure its cost once, add a row to `docs/perf-debt.md` (run, CPU and GPU cost, ideas). Over budget
    is still mergeable: `bash tools/check.sh accept-perf`, and the commit names the row. Speed is won back in
    optimisation batches down the debt list. **Never deferred, always bugs:** a stalled frame thread, a crash,
    a leak, a failing soak, or p99 above ~20 ms.
13. **Debug tools are for Claude too.** Everything about the running game is reachable without eyes:
    JSON stats on stdout, logs, state dumps, filmstrips, bots.
14. **Save tokens.** Hand big file reads, wide searches and boilerplate to a Haiku subagent
    (Agent tool, `model: haiku`); keep design, engine work and final verification yourself.

## Branches, review and merging

| Change touches | Review | Decision entry | Merge |
|---|---|---|---|
| `crates/engine`, `crates/server`, `crates/client`, shaders | Fresh reviewer reads the diff once (`/code-review`, or a subagent given the diff and task, not the author's summary). Answer every finding. | Per decision (principle 4) | Into main once tests + `check.sh fast` pass and the review is answered. Don't wait for the developer. Merge commit says what review found. |
| Only `crates/studio`, `tools/`, `docs/` | Fresh reviewer only if diff > ~300 lines | One per round | Into main once tests pass and `build/` is refreshed; tell the developer after. |

- A branch lives hours, not days, and takes main in before merging. Open taste calls go behind a setting or argument.
- **One session writes in an area at a time:** renderer (`crates/client` frame, gpu, shaders), server, world
  (`crates/engine` world, stream, mesh). Side-by-side sessions only across areas (Studio, data, tools, docs).
- View baselines and `tests/perf/baseline.json` are accepted on main after the merge
  (`.gitattributes` keeps main's; run `git config merge.ours.driver true` once per clone).
- Commits: imperative subject, body explains why. Other sessions share this checkout: stage files by
  path (a hook blocks `git add -A`, `.` and `-u`).

## Stack

- Rust 1.99.1 via rustup: `CARGO_HOME=~/Tools/rust/cargo`, `RUSTUP_HOME=~/Tools/rust/rustup`, `~/Tools/rust/cargo/bin`
  on PATH. wgpu 30, winit 0.30. sccache shared by all worktrees.
- Workspace: `crates/engine` (world on the cube-sphere grid, meshing, streaming, protocol; no window or GPU),
  `crates/server` (`technoape-server`), `crates/client` (`technoape`: window, renderer, benchmarks; runs a
  server on a thread unless `connect=`), `crates/bot` (`technoape-bot`, windowless players),
  `crates/studio` (`technoape-studio`, texture and creature tool). Techniques: `docs/research/voxel-rendering.md`.
- Libraries are chosen per system when it is built, each with a decision entry.

## Everyday commands

- `cargo test` (the Stop hook also runs it for crates you touched). Builds: `play` profile for trying things; `--release` (fat LTO, `target-cpu=native`) only
  for performance numbers.
- **After every change:** `bash tools/slot.sh measure bash tools/check.sh fast` (~95 s). The full gate
  `bash tools/check.sh` (~5 min) is for handovers; its JSON verdict is what "done" means.
- **After every runnable change:** `bash tools/playtest.sh build` refreshes `build/TechnoApe.exe` for the developer.
- **In a cloud session (Linux, no GPU):** `bash tools/linux-test.sh` runs the engine, server and bot tests
  (19 min and a first build of 6: in the background, or `-p <crate>`); the client, Studio and gate need the PC.
  Accept no baseline there, and a hash only of new worlds (`tests/same_ground.rs`).
- Wrap builds, tests and shots in `bash tools/slot.sh job …` so sessions share the PC.
- Bugs: F9 reports, crashes and freezes land in `bugs/`; read those first when asked about bugs.

**Load the matching skill before the task** (the reference lives there, not here):
- **run-and-film**: run flags, stand-and-look, filmstrips and GIFs, view baselines, builds, bug report layout.
- **gate-and-perf**: gate tiers, perf baseline and `accept-perf`, `slot.sh`, soak, replay, ground report, benchmark.
- **server-and-bots**: dedicated server and scripted bots.
- **studio**: textures, palette, maps, gait and swing tuning.
- **deploy** (`/deploy`, only when the developer asks): the home server.
Rules for `data/**` load by themselves from `.claude/rules/`.

## Conventions

- Dev box: Windows 11, Ryzen 5 5600X, RTX 3070 8 GB, 32 GB RAM. PowerShell or Git Bash; in Git Bash set
  `MSYS_NO_PATHCONV=1` before arguments starting with `/`.
- Game runs and benchmarks go off-screen or headless; kill runs that hang. One GPU-heavy run at a time.
- A feature's keys and commands go in `docs/playing.md`, not here.
- Prototypes are throwaway: one folder each; its README states the question and the measured answer.
- Tools live under `~\Tools\`, one folder each. The repo never names a person or a machine.
- `target/` is Claude's own. GitHub: https://github.com/Birtkak/TechnoApe.
