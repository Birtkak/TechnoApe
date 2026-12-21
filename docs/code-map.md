# Code map: where the lines are, what can go, what is slow

Counted on 2026-12-21 at 6674b096. "~" marks an estimate; the other counts come from a script over `git ls-files`.

## Where the lines are

| Area | Total | Tests | Game and tool code | Comment lines (in the total) |
|---|---|---|---|---|
| `crates/engine` | 92,399 | 36,832 | 55,567 | 13,503 |
| `crates/client` (Rust) | 52,100 | 11,207 | 40,893 | 7,197 |
| `crates/client` (shaders) | 6,516 | 0 | 6,516 | 1,396 |
| `crates/server` | 38,475 | 20,881 | 17,594 | 4,856 |
| `crates/studio` | 23,655 | 3,686 | 19,969 | 1,718 |
| `crates/bot` | 3,054 | 690 | 2,364 | 314 |
| `tools/`, `deploy/` scripts | about 1,950 | | | |
| **Code** | **about 218,000** | **73,300** | **about 144,700** | **28,984** |

Not in that total: `data/*.toml` 79,191 lines (models 48,518, `palette.toml` 8,994, `blocks.toml` 6,817).

Longest functions: `tick.rs` `tick` 1,390 lines, `frame.rs` `frame` 785 (its parts in `frame/`), `commands.rs` `order` 702,
`models.rs` `frame` 701, `play.rs` `build` 624, `play.rs` `act` 577, `gi.rs` `new` 519, `save.rs` `parse` 437.

**There is little copy-paste.** Runs of 7 or more identical lines add up to about 1,000 in all of `crates/`, half of them
in tests. The size is features and tests.

## Cuts

Done on 2026-12-21, 6,500 lines (entries 0535 and 0536): the readers of save versions 4 to 21, the rules of world
generations under 27, the nested reader of a save's tails, repeated setup, one-off measurement tests, and the Studio's
Maps and Structures pages. The table above counts before them.

Left, none decided:

| Cut | Lines | Risk | What it costs |
|---|---|---|---|
| Raise `OLDEST` from 27 to 30: Terra's maps 18 to 20, Luna's map 102 | ~150 | Medium | Worlds of generations 27 to 29 stop loading |
| Raise `OLDEST` to 33 instead: also maps 21 to 23, the one-grid water solve | ~300 (with the one above) | Medium | Worlds of generations 27 to 32 stop loading, the friends' build's world (generation 30) among them |
| `liquid.rs`: `Liquids::rain`, which only tests call now, and the branch for worlds without the water cycle | not counted | Low | Its tests move to the path the game takes |

Going well below 200,000 means dropping features or whole groups of tests.

**Leave alone:** the `*_ref` functions (`transport_ref`, `carry_out_ref`, `forget_matching_ref`, `rigid.rs` `substep_ref`).
They look like duplicates but are the slow reference an optimisation is tested against (CLAUDE.md, principle 5).

Which generation a save is: a cave cache in `saves/bakes/` carries it in its name (`caves-<seed>-<n>-g<gen>-<map hash>`).
The home server's worlds were not checked; do that before raising `OLDEST`.

## Slow spots

Measured ones are from `docs/perf-debt.md`; nothing was measured again for this survey.

- **Server, water:** the largest part named in the 50 bot soaks, 7.9 ms a tick on 2026-12-15 (`liquid.rs`, `step` and
  its passes); sending it was 2.9 ms on 2026-12-11.
- **GPU, low over a forest:** 10.1 ms p50, over the 8.3 ms budget alone. The shadow rays through leaves are 2.6 ms of it;
  two redesigns were tried and dropped (0531, 0532).
- **Item look-ups by name, not measured:** `ITEMS.named` makes a string and compares it with up to some 630 names.
  `play.rs` `sense` (the multimeter, with something in hand) and `frame/hear.rs` `hint` (the flint hint, with hints on) call it
  while playing. Look each id up once.
- **Model look-ups by name, not measured:** `models.rs` `frame` scans the list of some 480 models for every animal, player
  and cart it draws. A name-to-index map, made when the models load, replaces the scan.
- **Hard to optimise as they are:** `frame` (2,841 lines) and `tick` (1,390 lines). Splitting them into named stages saves no
  lines but makes each stage's cost and borrows visible; do it before the next speed batch in that area.
