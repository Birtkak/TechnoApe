#!/usr/bin/env python3
"""The windmill's models ([draft], progression.md's Big power; `server::wind`), a modern turbine's smooth white look (the developer,
2026-12-18; not the riveted machine casing): slim tapered blades (alone, and the root, middle and tip pieces a straight row joins into),
the bearing as a nacelle, a spinner hub, and white steel's painting (a general block). 32 px a metre; a blade lies across the model's z (the grid's i), as a
glass pane does. Every file goes on data/drafts.txt.

    python -I tools/paint_wind.py          (writes the model; `check` only checks it)
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_machines as pm  # noqa: E402
from paint_machines import Parts, pc  # noqa: E402
from paint_electric import check  # noqa: E402

DATA = pm.DATA


def white(face, x, y, w, h):
    """Smooth white-painted metal, a modern turbine's: lit on top, a calm shade down its sides, no rivets."""
    return pc.R("alumina", {"top": 7.0, "bottom": 5.8}.get(face, 6.2 if face in ("left", "right") else 6.6))


def box(m, at, size):
    """A white box `size` px (whole: a painting's pixels) round the middle `at` + `size` / 2 asked for."""
    whole = [max(1, int(round(v))) for v in size]
    m.box(tuple(a + (v - w) / 2 for a, v, w in zip(at, size, whole)), tuple(whole), white)


def chord(m, y0, y1, c, thick=2.0):
    """A blade's section from y0 to y1 px: a skin `c` px of chord across x, `thick` px through z, its middle half a px fuller each side,
    so it reads as an aerofoil rather than a plank. Centred on the cell's middle; three boxes side by side, none sharing a face."""
    x0, x1 = 16 - c // 2, 16 + c // 2
    q = max(1, c // 4)
    box(m, (x0, y0, 16 - thick / 2), (q, y1 - y0, thick))
    box(m, (x0 + q, y0, 16 - thick / 2 - 0.5), (x1 - x0 - 2 * q, y1 - y0, thick + 1))
    box(m, (x1 - q, y0, 16 - thick / 2), (q, y1 - y0, thick))


def blade_pieces():
    """A windmill blade and the pieces a straight row of them joins into (`engine::links::blade`): along the model's y, from the end
    toward the hub (y 0) to the end away from it; thin across z (the grid's i, the axle's way at turn 0)."""
    files = []
    # alone: a short blade of its own
    m = Parts("windmill blade")
    for y0, y1, c in [(0, 10, 14), (10, 20, 12), (20, 26, 9), (26, 30, 6), (30, 32, 4)]:
        chord(m, y0, y1, c)
    files += m.write("tin", "a slim white blade, narrowing to its tip")
    # the root: round where it joins the hub, flaring to its widest chord, then narrowing to the middles'
    m = Parts("windmill blade root")
    rounded(m, (12, 0, 12), (20, 5, 20), 2, along=1)
    for y0, y1, c in [(5, 9, 16), (9, 15, 18), (15, 23, 16), (23, 32, 13)]:
        chord(m, y0, y1, c)
    files += m.write("tin", "a white blade's root, round at the hub and flaring to its widest chord")
    m = Parts("windmill blade middle")
    chord(m, 0, 32, 12)
    files += m.write("tin", "a white blade's even middle")
    m = Parts("windmill blade tip")
    for y0, y1, c in [(0, 10, 12), (10, 18, 10), (18, 24, 8), (24, 28, 6), (28, 31, 4)]:
        chord(m, y0, y1, c)
    files += m.write("tin", "a white blade's tip, narrowing to a point")
    return files


def rounded(m, lo, hi, r, along=2):
    """A box from `lo` to `hi` px, its edges along axis `along` (2: z, 1: y) rounded by `r` px as a step: five slices side by side
    across it, none sharing a face."""
    u = 1 if along == 2 else 2
    a0, a1, b0, b1 = lo[0], hi[0], lo[u], hi[u]

    def put(x0, x1, y0, y1):
        at, size = [0, 0, 0], [0, 0, 0]
        at[0], size[0] = x0, x1 - x0
        at[u], size[u] = y0, y1 - y0
        at[along], size[along] = lo[along], hi[along] - lo[along]
        box(m, tuple(at), tuple(size))
    r = int(round(r))
    k = max(1, int(round(0.35 * r)))
    put(a0 + r, a1 - r, b0, b1)
    for x0, x1 in [(a0 + k, a0 + r), (a1 - r, a1 - k)]:
        put(x0, x1, b0 + k, b1 - k)
    for x0, x1 in [(a0, a0 + k), (a1 - k, a1)]:
        put(x0, x1, b0 + r, b1 - r)


def nacelle():
    """The windmill bearing as a modern turbine's nacelle: a white streamlined housing along its axle (the model's z), its tail running
    on over a shaft joined behind it (`link+z`, `link-z`), so the shaft is out of sight; the front, where the hub is, plain."""
    m = Parts("windmill bearing")
    rounded(m, (3, 4, 0), (29, 28, 32), 5)
    for side, body, cap in [("+z", (32, 56), (56, 65)), ("-z", (-24, 0), (-33, -24))]:
        m.part(f"link{side}", [4, 4, 4])
        rounded(m, (3, 4, body[0]), (29, 28, body[1]), 5)
        rounded(m, (6, 7, cap[0]), (26, 25, cap[1]), 5)
    return m.write("tin", "a white streamlined nacelle, its tail over the shaft behind it")


def hub():
    """The windmill hub: a white spinner, a round pod along the axle (the model's z), rounded at both ends."""
    m = Parts("windmill hub")
    for c, z0, z1 in [(10, 0, 1), (18, 1, 3), (24, 3, 6), (28, 6, 26), (24, 26, 29), (18, 29, 31), (10, 31, 32)]:
        rounded(m, (16 - c // 2, 16 - c // 2, z0), (16 + c // 2, 16 + c // 2, z1), c / 3.5)
    return m.write("tin", "a white round spinner")


def white_steel():
    """White steel's painting, 16 px a face (a general block, the developer 2026-12-18): smooth off-white painted plate, a faint lit
    edge along its top and left and a faint shade along its bottom and right, so stacked blocks read as one clean surface; no rivets,
    no rungs."""
    from PIL import Image
    from paint_clutter import rgb
    img = Image.new("RGBA", (16, 16))
    for y in range(16):
        for x in range(16):
            t = 7.0 if y == 0 or x == 0 else 6.0 if y == 15 or x == 15 else 6.6 - 0.25 * ((x * 7 + y * 3) % 5 == 0)
            img.putpixel((x, y), rgb(pc.R("alumina", t)))
    img.save(DATA / "textures" / "white steel.png")
    return ["data/textures/white steel.png"]


if __name__ == "__main__":
    names = ["windmill blade", "windmill blade root", "windmill blade middle", "windmill blade tip", "windmill bearing", "windmill hub"]
    if sys.argv[1:] != ["check"]:
        files = blade_pieces() + nacelle() + hub() + white_steel()
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    bad = check(names)
    print(f"{len(names)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
