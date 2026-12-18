#!/usr/bin/env python3
"""Oil ([draft]): the oil derrick, the refinery column's interface, its formed still and its sections, and the tar that seeps up over a
field, in the machine look of ADR 0477 (tools/paint_shop.py's casing, hatch, lamps and interface). A machine's front is -z. Every file
goes on data/drafts.txt.

    python -I tools/paint_oil.py          (writes the models; `check` only checks them)
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402
import paint_electric as pe  # noqa: E402
import paint_machines as pm  # noqa: E402
import paint_shop as ps  # noqa: E402
from paint_electric import dark, gland, grille, lamp, plain, round_  # noqa: E402
from paint_machines import Parts, casing, hatch, metal  # noqa: E402

DATA = pm.DATA
steel = lambda key, base=None: metal(("oil", key), ramp="steel", base=base)
red = lambda key: metal(("oil red", key), ramp="ember", base=4.6)


def lattice(m, x0, z0, side, y0, tall, key):
    """A square steel lattice tower `side` px wide from height y0, `tall` px: a leg at each corner, a girt round it every 16 px and a
    brace across each side between them."""
    for k, (x, z) in enumerate([(x0, z0), (x0 + side - 2, z0), (x0, z0 + side - 2), (x0 + side - 2, z0 + side - 2)]):
        m.box((x, y0, z), (2, tall, 2), steel((key, "leg")), share=(key, "leg"))
    for y in range(int(y0) + 14, int(y0 + tall), 16):
        # (set in from the legs' faces: no two boxes paint one face)
        m.box((x0 + 0.3, y, z0 + 0.5), (side, 2, 1), steel((key, "girt")), share=(key, "girt"))
        m.box((x0 + 0.3, y, z0 + side - 1.5), (side, 2, 1), steel((key, "girt")), share=(key, "girt"))
        m.box((x0 + 0.5, y + 0.3, z0 + 0.2), (1, 2, side), steel((key, "girt z")), share=(key, "girt z"))
        m.box((x0 + side - 1.5, y + 0.3, z0 + 0.2), (1, 2, side), steel((key, "girt z")), share=(key, "girt z"))
        # a brace up each face from this girt to the one under it, leaning 45 degrees
        m.box((x0 + side / 2 - 0.5, y - 9, z0 + 0.1), (1, 18, 1), steel((key, "brace")), (0, 0, 45), share=(key, "brace"))
        m.box((x0 + side / 2 - 0.5, y - 9, z0 + side - 1.1), (1, 18, 1), steel((key, "brace")), (0, 0, -45), share=(key, "brace"))


def oil_derrick():
    """A steel skid; at its back a riveted drive house (its hatch, a lamp, a cable gland, a grille); over the well in its middle a lattice
    mast three blocks high with a crown block and sheave on top, a cable down to a travelling block; at its foot the well's valve tree,
    red valve wheels on it."""
    m = Parts("oil derrick", w=256)
    m.box((0, 0, 0), (32, 3, 32), steel("skid", 3.2))
    # the drive house at the back (+z)
    m.box((3, 2.9, 22), (26, 14, 9), casing)
    m.box((5, 5, 21.2), (22, 10, 1), hatch)
    lamp(m, 7, 9, 20.6, "glaze green", 5.4, ("derrick", "on"))
    gland(m, 22.5, 6, 21.2)
    m.box((12, 8, 20.8), (7, 5, 1), grille, share="derrick grille")
    # the mast over the well
    lattice(m, 6, 3, 20, 3, 88, "derrick")
    m.box((4, 90.8, 1), (24, 3, 24), steel("crown deck", 4.4))
    round_(m, "x", 12, 8, 10, steel("sheave", 5.0), (98, 13), "derrick sheave")
    m.box((15.5, 40, 12.5), (1, 56, 1), dark, share="derrick line")
    m.box((13, 34, 10), (6, 7, 6), steel("travelling block", 4.0))
    m.box((15, 30, 12), (2, 4, 2), metal("hook", ramp="bronze"))
    # the well's valve tree in the middle of the floor
    round_(m, "y", 2.9, 3, 10, steel("well flange", 4.8), (16, 13), "derrick flange")
    m.box((14, 5.8, 11.5), (4, 18, 4), steel("tree", 4.6))
    for k, y in enumerate([10, 17]):
        round_(m, "z", 9.6, 1, 7, red(("wheel", k)), (16, y), ("derrick wheel", k))
    m.box((18, 13, 12), (8, 2, 2), steel("flow line", 4.2))
    more = """
[[point]]
name = "well"
part = "body"
at = [2, 0.5, 1.6]

[[point]]
name = "crown"
part = "body"
at = [2, 12.3, 1.6]

[[state]]
name = "working"
effects = [{ effect = "smoke", point = "crown" }]
sound = "dynamo.hum"
"""
    return m.write("hematite", "a steel skid, a drive house at its back, a lattice mast three blocks high over the well's red-wheeled valve tree", more=more)


def shell(m, key, formed):
    """A column section: a steel shell (an octagon a block high) with a weld band at its foot and head, a vapour draw-off pipe on its
    -x side, a ladder up its +z side; formed, a green lamp on its band."""
    round_(m, "y", 0, 32, 28, plain("steel", 4.6), (16, 16), (key, "shell"))
    for k, y in enumerate([0.5, 29.5]):
        round_(m, "y", y, 2, 31, steel((key, "band"), 5.4), (16, 16), (key, "band"))
    m.box((-1, 12, 14), (4, 4, 4), steel((key, "draw-off"), 4.2))
    m.box((-3, 6, 14.5), (2, 10, 3), steel((key, "draw-off pipe"), 4.0))
    for x in [10.5, 19.5]:
        m.box((x, 0, 30.5), (2, 32, 2), steel((key, "ladder")), share=(key, "ladder rail"))
    for y in range(3, 32, 6):
        m.box((12.5, y, 31.2), (7, 1, 1), steel((key, "rung")), share=(key, "rung"))
    if formed:
        pe.lamp(m, 14, 24, 1.4, "glaze green", 5.5, (key, "lamp"))


def column_section():
    m = Parts("column section", w=256)
    shell(m, "section", False)
    return m.write("hematite", "a round steel column shell a block high, weld bands, a draw-off pipe and a ladder up its back")


def column_tray():
    m = Parts("column tray", w=256)
    shell(m, "tray", True)
    return m.write("hematite", "the column section formed: a green lamp on its band")


def refinery_column_interface():
    m = Parts("refinery column interface", w=256)
    ps.interface(m, "still", False)
    return m.write("hematite", "a riveted steel block, a dark viewport, an ammeter, two lamps and copper bus studs in the frame on its front")


def refinery_column():
    """The formed column's still: its interface glowing, and on each side a fraction's outlet, a steel pipe stub with a red valve wheel."""
    m = Parts("refinery column", w=256)
    ps.interface(m, "still", True)
    for k, (x, y) in enumerate([(-3, 22), (-3, 12), (32, 17)]):
        m.box((x, y, 12), (3, 6, 6), steel(("outlet", k), 4.2), share="still outlet")
        round_(m, "x", x + (-1 if x < 0 else 3), 1, 6, red(("outlet wheel", k)), (y + 3, 15), ("still wheel", k))
    more = """
[[point]]
name = "still"
part = "body"
at = [1.4, 1.2, -0.3]

[[state]]
name = "lit"
light = { point = "still", colour = "lamp", strength = 0.6 }
sound = "furnace.burn"

[[state]]
name = "working"
light = { point = "still", colour = "lamp", strength = 0.9 }
sound = "furnace.burn"
"""
    return m.write("hematite", "the interface glowing, a fraction's outlet with a red valve wheel on three sides", more=more)


def bitumen():
    """Tar seeping up over an oil field: black glossy lumps, a sheen on their tops."""
    m = pc.Model("bitumen", 256)
    tar = lambda face, x, y, w, h: pc.R("coal lump", 2.6 if face == "top" and (x + y) % 3 == 0 else 0.9)
    m.box((8.5, 0, 10), (13, 3, 11), tar, (0, 20, 0))
    m.box((12, 2.6, 12), (7, 3, 6), tar, (0, 35, 0))
    m.box((19, 0, 17), (5, 2, 5), tar)
    return m.write("coal", "black glossy lumps of tar", item=0.4)


def items():
    """The column's fractions as items: steel cans with a band of their colour (naphtha green, diesel red, lubricant gold), the heavy
    residue a small black drum; and the crude oil bucket, the copper bucket full of black crude."""
    import paint_buckets as pb
    w = []
    for name, band in [("naphtha", "glaze green"), ("diesel", "ember"), ("lubricant", "bronze")]:
        m = pc.Model(name, 256)
        m.box((9, 0, 12), (14, 16, 8), pc.metal((name, "can"), None, "steel"))
        m.box((8.5, 6, 11.5), (15, 4, 1), pc.metal((name, "band"), None, band))
        m.box((11, 16, 14), (3, 3, 3), pc.metal((name, "spout"), None, "steel"))
        m.box((16, 16, 15), (6, 2, 2), pc.metal((name, "handle"), None, "steel"))
        w += m.write("hematite", f"a steel can of {name}, a band of its colour", item=0.5)
    m = pc.Model("heavy residue", 256)
    round_(m, "y", 0, 14, 12, lambda face, x, y, w_, h: pc.R("coal lump", 1.2 + (0.8 if face == "top" else 0)), (16, 16), "drum")
    round_(m, "y", 13.9, 1, 15, pc.metal("drum lid", None, "steel"), (16, 16), "drum lid")
    w += m.write("coal", "a small black drum of tar-thick residue", item=0.5)
    w += pb.bucket("crude oil bucket", 1.0, "a beaten copper bucket, full of black crude", liquid="coal lump")
    # (as full as it is: the part-full buckets, as water's)
    for band, fill in ((1, 0.3), (2, 0.55), (3, 0.8)):
        w += pb.bucket(f"crude oil bucket {band}", fill, f"a beaten copper bucket, {int(fill * 100)}% of black crude", liquid="coal lump")
    return w


MAKERS = [oil_derrick, column_section, column_tray, refinery_column_interface, refinery_column]
NAMES = ["oil derrick", "column section", "column tray", "refinery column interface", "refinery column", "naphtha", "diesel", "lubricant",
         "heavy residue", "bitumen", "crude oil bucket", "crude oil bucket 1", "crude oil bucket 2", "crude oil bucket 3"]

if __name__ == "__main__":
    if sys.argv[1:] != ["check"]:
        files = sum((f() for f in MAKERS), []) + bitumen() + items()
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    bad = pe.check(NAMES)
    print(f"{len(NAMES)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
