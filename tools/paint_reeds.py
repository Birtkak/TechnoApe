"""Repaint the reeds: fuller stalks with joints, leaves and cattail heads, so a reed bed reads as reeds rather than
as thin ribbons (bugs/2026-12-06_12-51-13 and _12-51-31).

    python -I out/paint_reeds.py

Writes data/plants/reeds.png, .1, .2, .3 and reeds.back.png (the inside of a stand, darker) from data/palette.toml.
"""
import hashlib
import tomllib
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data"
OUT = DATA / "plants"
PAL = {c["name"]: c["rgb"] for c in tomllib.loads((DATA / "palette.toml").read_text(encoding="utf-8"))["colour"]}
W, H = 32, 64


def rgb(name):
    h = PAL[name]
    return (int(h[1:3], 16), int(h[3:5], 16), int(h[5:7], 16), 255)


def rnd(*k):
    return int.from_bytes(hashlib.blake2b(repr(k).encode(), digest_size=4).digest(), "little") / 2**32


def reed(seed, back=False):
    """A stand of reeds: twelve to fourteen two-pixel stalks with joints, some with cattail heads, and long leaves
    arching out of the base. `back`: the inside of a stand, a shade darker."""
    img = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    dark, mid, lit = ("reed shade", "reed", "reed lit") if not back else ("reed shade", "reed shade", "reed")
    dry = ("dry grass dark", "dry grass", "dry grass light")
    head = ("log dark", "log", "log shade") if not back else ("log dark", "log dark", "log")
    stalks = 8 + int(rnd(seed, "n") * 2)
    for k in range(stalks):
        x0 = int((k + 0.5) * W / stalks + (rnd(seed, k, "x") - 0.5) * 2.2)
        top = int(H * (0.55 + 0.42 * rnd(seed, k, "h")))
        bend = (rnd(seed, k, "b") - 0.5) * 0.22
        cols = dry if rnd(seed, k, "dry") < 0.25 else (dark, mid, lit)
        for y in range(H):
            t = y / H
            cx = x0 + int(round(bend * (H - y)))
            joint = y % 11 == 3
            for dx, tone in ((0, cols[0]), (1, cols[2] if not joint else cols[1])):
                x = cx + dx
                if 0 <= x < W and y >= H - top:
                    img.putpixel((x, y), rgb(tone))
        # a cattail head on half of the stalks: two pixels wide, seven tall, rounded at its top and foot
        if rnd(seed, k, "head") < 0.45:
            cx = x0 + int(round(bend * (H - top)))
            for y in range(H - top, H - top - 7, -1):
                if y < 0:
                    continue
                wide = 1 if y in (H - top, H - top - 6) else 0
                for dx in range(-wide, 2 + wide):
                    x = cx + dx
                    if 0 <= x < W:
                        img.putpixel((x, y), rgb(head[0] if dx < 0 else head[2] if dx > 0 else head[1]))
    # leaves: three or four long thin blades arching out of the base
    for k in range(4):
        x0 = int(2 + rnd(seed, k, "lx") * (W - 4))
        side = 1 if rnd(seed, k, "ls") < 0.5 else -1
        length = int(16 + 16 * rnd(seed, k, "ll"))
        for t in range(length):
            x = x0 + int(side * (t * t) / (length * 1.6))
            y = H - 1 - t
            if 0 <= x < W and y >= 0:
                img.putpixel((x, y), rgb("reed" if t < length - 2 else "reed lit"))
    return img


if __name__ == "__main__":
    for k, name in enumerate(["reeds", "reeds.1", "reeds.2", "reeds.3"]):
        reed(("reeds", k)).save(OUT / f"{name}.png")
    reed(("reeds", 0), back=True).save(OUT / "reeds.back.png")
    print("reeds.png, .1, .2, .3 and .back")
