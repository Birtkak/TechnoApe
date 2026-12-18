#!/usr/bin/env python3
"""Oil's block paintings ([draft]): oil-bearing limestone is limestone's painting with crude soaked into it (about half its pixels the coal
ramp's tone of the same place in the run, the pores' oil, in soft patches), asphalt is gravel's painting in the coal ramp's darks (the
stones bound in tar). Every pixel a palette colour, as data/palette.toml's ramps run.

    python -I tools/paint_oil_textures.py
"""
import random
import tomllib
from pathlib import Path

from PIL import Image

DATA = Path(__file__).resolve().parent.parent / "data"
pal = tomllib.loads((DATA / "palette.toml").read_text(encoding="utf-8"))["colour"]
ramps = {}
for c in pal:
    if "ramp" in c:
        ramps.setdefault(c["ramp"], []).append(tuple(int(c["rgb"][k:k + 2], 16) for k in (1, 3, 5)))
place = {rgb: (r, k) for r, cs in ramps.items() for k, rgb in enumerate(cs)}


def recolour(src, dst, to, share, lift=0):
    """Each pixel of a ramp in `src` to the same place in ramp `to` (moved `lift` along it), with chance `share` in soft patches."""
    im = Image.open(DATA / "textures" / src).convert("RGBA")
    rng = random.Random(dst)
    w, h = im.size
    cell = [[rng.random() for _ in range(w // 4 + 2)] for _ in range(h // 4 + 2)]
    px = im.load()
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            at = place.get((r, g, b))
            soak = (cell[y // 4][x // 4] + rng.random()) / 2 < share
            if at and a and soak:
                run = ramps[to]
                k = min(len(run) - 1, max(0, round(at[1] * (len(run) - 1) / max(1, len(ramps[at[0]]) - 1)) + lift))
                px[x, y] = run[k] + (a,)
    im.save(DATA / "textures" / dst)


for face in ["", "_side"]:
    recolour(f"limestone{face}.png", f"oil-bearing limestone{face}.png", "coal", 0.55)
recolour("gravel.png", "asphalt.png", "coal", 1.0, lift=0)
print("ok")
