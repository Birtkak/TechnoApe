# Docs

- **[`design/`](design/)**: what the game is and should be. Start with [`vision.md`](design/vision.md) (ground
  truth), [`fundamentals.md`](design/fundamentals.md) (what the code must do) and
  [`progression.md`](design/progression.md) (the ages). One file per system; each opens with its status.
  How every system tells the player something: [`telling.md`](design/telling.md); what a player can lay over the world:
  [`overlays.md`](design/overlays.md). The world after the ending, a plan:
  [`indigenti-world.md`](design/indigenti-world.md).
- **[`decisions/`](decisions/)**: what holds today, one file per topic, every entry dated and numbered.
  "ADR NNNN" anywhere is looked up in [`INDEX.md`](decisions/INDEX.md); `archive/` keeps the old one-file records.
- **[`plans/`](plans/)**: what is being built next: [`roadmap.md`](plans/roadmap.md) (done, in work, next, later) and a list per age or round:
  [steam](plans/steam-age.md), [power](plans/power.md), [electric](plans/electric-age.md), [electric to space](plans/electric-to-space.md),
  [rocket parts](plans/rocket-parts.md).
- **[`research/`](research/)**: what other games and papers do, written up before a round of work.
- [`simulation.md`](simulation.md): how the world is simulated, for readers new to the project.
- [`playing.md`](playing.md): keys, chat commands and scripted input.
- [`code-map.md`](code-map.md): where the lines of code are, what could still go, what is slow.
- [`perf-debt.md`](perf-debt.md): what features cost that has not been won back yet; [`benchmarks.md`](benchmarks.md):
  the shared benchmark's history.
- `images/`, `media/`: pictures and clips the docs and the top README show.

Spikes and their measured answers are in [`../prototypes/`](../prototypes/README.md).
