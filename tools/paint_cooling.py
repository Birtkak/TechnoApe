#!/usr/bin/env python3
"""Cooling, vacuum and the clean room ([draft], progression.md Electric steps 9 and 10): the chip fab's 4 x 4 x 4 model (ADR 0506 amended)
and the cooling tower's interface and formed heart, in the machine look of ADR 0477 (tools/paint_machines.py's casing, hatch frame, metal
and lamps; tools/paint_electric.py's glass, grilles, lamps, glands and gauges). 32 px a metre; a machine's front is -z, its body along +z
(the grid's i) and across +x (the grid's j). Every file goes on data/drafts.txt.

    python -I tools/paint_cooling.py          (writes the three models; `check` only checks them)
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_machines as pm  # noqa: E402
from paint_machines import CASING_TONES, Parts, hatch, metal, pc  # noqa: E402
from paint_electric import check, gauge, gland, glass, grille, lamp  # noqa: E402

DATA = pm.DATA


def flat(t):
    return lambda face, x, y, w, h: CASING_TONES[t]


def plates(m, lo, hi, key):
    """A hatch frame about a metre square on every metre of each face of the box from `lo` to `hi` (px) but its bottom, standing a pixel
    out: the calm riveted casing of ADR 0477, one frame a hatch."""
    (x0, y0, z0), (x1, y1, z1) = lo, hi
    n = lambda a, b: max(1, round((b - a) / 32))
    (nx, ny, nz) = (n(x0, x1), n(y0, y1), n(z0, z1))
    (px, py, pz) = ((x1 - x0) / nx, (y1 - y0) / ny, (z1 - z0) / nz)
    for i in range(nx):
        for j in range(ny):
            m.box((x0 + px * i + 1, y0 + py * j + 1, z0 - 0.9), (int(px) - 2, int(py) - 2, 1), hatch, share=f"{key} front")
            m.box((x0 + px * i + 1, y0 + py * j + 1, z1 - 0.1), (int(px) - 2, int(py) - 2, 1), hatch, share=f"{key} back")
    for i in range(nz):
        for j in range(ny):
            for x in (x0 - 0.9, x1 - 0.1):
                m.box((x, y0 + py * j + 1, z0 + pz * i + 1), (1, int(py) - 2, int(pz) - 2), hatch, share=f"{key} side")
    for i in range(nx):
        for j in range(nz):
            m.box((x0 + px * i + 1, y1 - 0.1, z0 + pz * j + 1), (int(px) - 2, 1, int(pz) - 2), hatch, share=f"{key} top")


def chip_fab():
    """The chip fab, 4 m a side (ADR 0506 amended): a calm riveted cabinet of hatches on a steel plinth. Its front's middle is a clear inlay,
    a window into the bright clean chamber where an arm stands over a wafer under a violet lamp; filter grilles on its roof; a bronze
    vacuum port on its left side at the foot, where the pump goes; lamps, a gauge and a gland on its front's sill."""
    m = Parts("chip fab", w=512)
    m.box((-32, 0, 0), (128, 3, 128), metal("fab plinth", ramp="steel", base=3.0))
    m.box((-31.5, 2.9, 0.5), (127, 125, 127), flat("m"))
    plates(m, (-31.5, 2.9, 0.5), (95.5, 127.9, 127.5), "fab")
    # the window: a clear inlay two metres by one and a half in a dark frame, a shallow bright chamber behind it, lit
    m.box((0, 42, -0.6), (64, 52, 1), lambda face, x, y, w, h: pc.R("tin", 6.6 if (x // 8 + y // 8) % 2 else 6.1))
    m.box((1, 43, -4.4), (62, 1, 4), lambda face, x, y, w, h: pc.R("tin", 7))
    m.box((22, 44, -3.6), (20, 1, 2), lambda face, x, y, w, h: pc.R("indigo", 5.0 + (x + y) % 2))
    m.box((30.5, 45, -2.2), (3, 28, 1), metal("fab arm", ramp="steel"))
    m.box((24, 73, -3.8), (16, 3, 3), metal("fab arm head", ramp="steel"))
    m.box((26, 72.4, -3.4), (12, 1, 2), lambda face, x, y, w, h: pc.R("indigo", 6.8))
    m.box((-1, 41, -5.2), (66, 54, 1), glass)
    for k, (at, size) in enumerate([((-3, 39, -5.6), (70, 3, 5)), ((-3, 94, -5.6), (70, 3, 5)), ((-3, 42, -5.6), (3, 52, 5)), ((64, 42, -5.6), (3, 52, 5))]):
        m.box(at, size, flat("d" if k else "s"), share=("fab frame", k))
    # the sill: lamps, the gauge, the gland
    lamp(m, 4, 14, -1.0, "glaze green", 5.4, "fab on")
    lamp(m, 10, 14, -1.0, "indigo", 5.6, "fab lamp")
    gauge(m, 18, 12.5, -1.0)
    gland(m, 50, 13, -1.0)
    # the roof's filters
    for k, x in enumerate([-24, 8, 40, 72]):
        m.box((x, 128.6, 24), (16, 1, 80), grille, share="fab filter")
    # the vacuum port: a bronze flange and its bore on the left side's foot
    m.box((-34, 8, 8), (3, 18, 18), metal("fab port", ramp="bronze", base=4.6))
    m.box((-34.6, 13, 13), (1, 8, 8), lambda face, x, y, w, h: pc.R("coal lump", 0.6))
    more = """
[[point]]
name = "chamber"
part = "body"
at = [4, 8, 0.5]

[[state]]
name = "working"
light = { point = "chamber", colour = "lamp", strength = 0.6 }
sound = "dynamo.hum"
"""
    return m.write("tin", "a chip fab four metres a side: a riveted cabinet of hatches, a clear window over its bright chamber, filters on its roof", more=more)


def tower_front(m):
    """The interface's own cell: a slatted concrete block with a steel basin's front, the pipe's bronze flange and a gauge, in a hatch."""
    m.box((0, 0, 0), (32, 32, 32), lambda face, x, y, w, h: pc.R("pebble", 4.4 + 0.6 * ((y // 4) % 2)))
    m.box((2, 2, -0.9), (28, 28, 1), hatch)
    m.box((5, 4, -1.6), (22, 9, 1), metal("tower basin", ramp="steel", base=3.6))
    m.box((12, 15, -2.6), (8, 8, 2), metal("tower flange", ramp="bronze", base=4.6))
    m.box((14, 17, -3.2), (4, 4, 1), lambda face, x, y, w, h: pc.R("coal lump", 0.6))
    gauge(m, 21.5, 23, -1.0)
    lamp(m, 5, 24, -1.0, "glaze green", 5.4, "tower lamp")


def cooling_tower_interface():
    m = Parts("cooling tower interface")
    tower_front(m)
    return m.write("tin", "a slatted block with a steel basin, a bronze pipe flange, a gauge and a lamp in a hatch")


def cooling_tower():
    """The formed tower's heart: its interface's front, and over the 3 x 3 x 3 of slats a flared concrete lip round the draught's mouth,
    the plume's points in it."""
    m = Parts("cooling tower", w=512)
    tower_front(m)
    stone = lambda key: lambda face, x, y, w, h: pc.R("pebble", 5.0 + 0.4 * ((x // 4 + y // 4) % 2))
    for k, (at, size) in enumerate([((-34, 96, -2), (100, 6, 6)), ((-34, 96, 92), (100, 6, 6)), ((-34, 96, 4), (6, 6, 88)), ((60, 96, 4), (6, 6, 88))]):
        m.box(at, size, stone(k), share=f"tower lip {k}")
    m.box((-28, 96.2, 4), (88, 1, 88), lambda face, x, y, w, h: pc.R("coal lump", 0.5 + 0.3 * ((x // 6 + y // 6) % 2)))
    more = """
[[point]]
name = "plume"
part = "body"
at = [2, 12.5, 6]

[[point]]
name = "plume left"
part = "body"
at = [-1, 12.5, 4]

[[point]]
name = "plume right"
part = "body"
at = [5, 12.5, 8]

[[state]]
name = "working"
effects = [{ effect = "tower plume", point = "plume" }, { effect = "tower plume", point = "plume left" }, { effect = "tower plume", point = "plume right" }]
"""
    return m.write("tin", "the interface, and a flared concrete lip over the tower's slats where its plume rises", more=more)


def textures():
    """The single blocks' paintings, 16 px a face, in the palette's colours: the radiator's copper fins on their pipe, the tower's grey slats
    on a steel frame, and the air filter's pale pleated mat in a hatch's frame (ADR 0477's look); and the chip fab's body, a speck of a
    model inside the fab's own (`chip fab body`: its cells are drawn by the fab)."""
    from PIL import Image
    from paint_clutter import rgb

    def paint(name, f):
        img = Image.new("RGBA", (16, 16))
        for y in range(16):
            for x in range(16):
                img.putpixel((x, y), rgb(f(x, y)))
        img.save(DATA / "textures" / f"{name}.png")
        return f"data/textures/{name}.png"

    def radiator(x, y):
        if y in (7, 8):
            return pc.R("copper nugget", 5.6 if y == 7 else 3.6)
        return pc.R("copper nugget", 6.0) if x % 2 == 0 else pc.R("coal lump", 1.4)

    def slat(x, y):
        if x in (0, 15):
            return CASING_TONES["s" if x else "l"]
        return pc.R("pebble", 5.4 if y % 4 == 0 else 3.0 if y % 4 == 3 else 4.4)

    def filt(x, y):
        return hatch("side", x * 2, y * 2, 32, 32) if min(x, y, 15 - x, 15 - y) < 2 else pc.R("tin", 6.4 if x % 2 else 5.4)
    files = [paint("radiator", radiator), paint("tower slat", slat), paint("tower wall", slat), paint("air filter", filt)]
    m = Parts("chip fab body")
    m.box((15, 15, 15), (1, 1, 1), lambda face, x, y, w, h: CASING_TONES["m"])
    return files + m.write("tin", "a speck inside the chip fab's own model: the fab's body cells are drawn by the fab")


MAKERS = [chip_fab, cooling_tower_interface, cooling_tower, textures]

if __name__ == "__main__":
    names = ["chip fab", "cooling tower interface", "cooling tower", "chip fab body"]
    if sys.argv[1:] != ["check"]:
        files = sum((f() for f in MAKERS), [])
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    bad = check(names)
    print(f"{len(names)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
