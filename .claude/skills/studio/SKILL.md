---
name: studio
description: Use technoape-studio (crates/studio) headless to check or render textures and the palette, draw maps, shoot Studio pages, or tune a creature's gait or the hand swing by numbers.
---

# The Studio (ADR 0044, 0046)

`technoape-studio` paints `data/textures/*.png` from `data/palette.toml`; handed over as
`build/TechnoApeStudio.exe`. **Never open the window yourself**: every mode below is headless and prints one JSON line.

| Mode | Does |
|---|---|
| `check=1` | Checks the palette and every texture; exit 1 names file and pixel. |
| `drafts=1` | Processes `data/drafts.txt`. |
| `render=<png> sheet=out/x.png` | 3 x 3 render sheet of a texture. |
| `shot=out/x.png [open=<block>] [page=palette]` | One off-screen frame of the window. Read it. |
| `map=<name> out=out/x.png [frame=k]` | Draws a map from `data/maps/`; an animated one as a strip (ADR 0153). |

## Creature gaits and the hand swing
- **See a gait** (ADR 0259): `shot=out/x.png page=Fauna "cmd=open:Fauna:ape,look:ape chimp brown,view:side,speed:4.3,scene:none" frames=8`
  gives eight held points of the stride from the side on one sheet. Use this, not filming in the world.
- **Tune by numbers** (ADR 0171): `tune=-` opens a stdin session, one JSON line per command, no window:
  `creature boar`, `set swing 28`, `gait run`, `sweep swing 10 50 9`, `film out/x.png`, `save`. It reports foot
  slide, drift, sink and hover. `hand` switches to the swing in `data/hand.toml` (strike time, travel, speed; ADR 0172).
  Tune with this, not with shots.
