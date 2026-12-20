---
paths:
  - "data/**"
---

# Editing data files

- Content (items, recipes, machines, materials, biomes) is data with a schema and tests; keep both in step
  with the file.
- `blocks.toml`, `items.toml`, `creatures.toml`, `herds.toml` and `effects.toml` reload live in a running game.
  Live reload only handles a row **changed or added**, never removed, renamed or moved (ADR 0134); those need a restart.
- Textures come from `data/palette.toml` via the Studio; run `technoape-studio check=1` after touching either.
