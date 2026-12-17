#!/usr/bin/env python3
"""What uses the planet's own gravity ([draft]): the gravity rail (straight and its slope), the gravimeter and the packed hydrogen balloon, in
the machine look of ADR 0477 (tools/paint_machines.py's casing, hatch frame, metal and lamps; tools/paint_electric.py's gauge, lamp and glass):
painted boxes at 32 px a metre, a calm riveted casing, one frame a hatch, clear inlays. Every file goes on data/drafts.txt.

    python -I tools/paint_gravity.py          (writes the models; `check` only checks them)
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_machines as pm  # noqa: E402
from paint_machines import CASING_TONES, Parts, casing, dial, hatch, metal, pc, tone, wood  # noqa: E402
from paint_electric import check, dark, gauge, glass, glow, lamp  # noqa: E402

DATA = pm.DATA


def polished(face, x, y, w, h):
    """Polished steel rail: bright along its head, the casing's greys down its web."""
    if face == "top":
        return tone("steel", 6.4 + 0.6 * pc.rnd("polished", x // 4, y))
    return tone("steel", 5.0 - 1.6 * y / max(1, h - 1))


def steel_sleeper(key):
    return metal(("gravity sleeper", key), ramp="steel", base=3.6)


def gravity_rail():
    """Two polished steel rails on four steel sleepers, each clamped by a bronze chair: the rail a cart falls along and loses nothing."""
    m = Parts("gravity rail", w=256)
    for k in range(4):
        m.box((3, 0, 2 + 8 * k), (26, 2, 4), steel_sleeper(k), share="gravity sleeper")
        for x in (5, 23):
            m.box((x, 1.9, 2.5 + 8 * k), (4, 1, 3), metal("gravity chair", ramp="bronze"), share="gravity chair")
    for x in (6, 24):
        m.box((x, 2.8, 0), (2, 3, 32), polished, share="gravity rail head")
    return m.write("hematite", "two polished steel rails clamped in bronze chairs on steel sleepers")


def gravity_rail_slope():
    """The same rails up from its -z side at the floor to its +z side a block higher, on a riveted steel trestle."""
    m = Parts("gravity rail slope", w=256)
    r = math.sqrt(0.5)

    def lean(x, along, up, size, paint, share=None):
        d = up + size[1] / 2
        m.box((x, 16 + along * r + d * r - size[1] / 2, 16 + along * r - d * r - size[2] / 2), size, paint, (-45, 0, 0), share)

    for k in range(5):
        lean(3, -18 + 9 * k, 0, (26, 2, 4), steel_sleeper(("slope", k)), "gravity slope sleeper")
    for x in (6, 24):
        lean(x, 0, 2, (2, 3, 46), polished, "gravity slope rail")
    for x in (5, 23):
        m.box((x, 0, 27), (4, 26, 4), metal(("trestle", x), ramp="steel", base=4.0), share="gravity trestle")
        m.box((x + 0.2, 0, 14), (4, 13, 4), metal(("trestle short", x), ramp="steel", base=4.0), share="gravity trestle short")
    m.box((4, 10, 27.5), (24, 3, 3), metal("trestle beam", ramp="steel", base=4.4))
    return m.write("hematite", "two polished steel rails up a riveted steel trestle")


def gravimeter():
    """A squat riveted steel case on three levelling feet: a hatch frame on its front with the dial and a lamp, a glass cylinder on top where the
    spring and its weight hang (the clear inlay), a levelling bubble and a bronze reading knob."""
    m = Parts("gravimeter", w=256)
    iron = lambda key, base=None: metal(("gravimeter", key), ramp="steel", base=base)
    # the three feet and their screws, the tripod plate on them
    for k, (x, z) in enumerate([(14, 3), (4, 24), (24, 24)]):
        m.box((x, 0, z), (4, 1, 4), iron(("foot", k), 3.4), share="gravimeter foot")
        m.box((x + 1, 0.9, z + 1), (2, 4, 2), metal(("screw", k), ramp="bronze"), share="gravimeter screw")
    m.box((3, 4.8, 3), (26, 2, 26), iron("plate", 4.2))
    # the case: the casing's own plate, a hatch frame on its front (-z) holding the dial and the lamp
    m.box((6, 6.6, 6), (20, 14, 20), casing)
    m.box((8, 7.6, 5.4), (16, 12, 1), hatch)
    gauge(m, 9.5, 9.6, 5.4)
    lamp(m, 18.5, 13.6, 5.0, "glaze green" if "glaze green" in pc.RAMPS else "malachite", 5.4, "gravimeter lamp")
    m.box((19, 9.6, 4.9), (3, 2, 1), dark)
    # the spring's glass tube on top, its weight inside, the cap
    m.box((12, 20.4, 12), (8, 9, 8), glass)
    m.box((15, 22.5, 15), (2, 5, 2), metal("gravimeter spring", ramp="tin"))
    m.box((14, 21.0, 14), (4, 2, 4), metal("gravimeter weight", ramp="bronze"))
    m.box((11, 29.2, 11), (10, 2, 10), iron("cap", 4.6))
    # the level's bubble and the reading knob on the case's top
    m.box((21, 20.4, 8), (4, 1, 4), lambda face, x, y, w, h: pc.R("glint", 6.5) if face == "top" and (x, y) == (1, 1) else pc.R("malachite", 5.2))
    m.box((7.5, 20.4, 21), (4, 3, 4), metal("gravimeter knob", ramp="bronze"))
    return m.write("hematite", "a riveted steel case on three levelling feet, a dial and lamp in its hatch, a glass spring tube on top")


def wicker(face, x, y, w, h):
    """A woven basket: reed strands over and under in pixels of two, a darker rim at its top."""
    if face != "top" and y < 2:
        return pc.R("reed", 2.6)
    return pc.R("reed", 4.6 if (x // 2 + y // 2) % 2 else 3.4)


def canvas(face, x, y, w, h):
    """The envelope's varnished cloth, folded: red and cream gores in bands, a shaded fold every few pixels."""
    gore = "red petal" if (x // 6) % 2 else "fat"
    return pc.R(gore, (5.4 if gore == "fat" else 4.2) - (1.2 if y % 5 == 0 else 0.0))


def balloon():
    """The packed hydrogen balloon: a wicker basket with its folded envelope bundled on it under a net of cord, the fill valve for a hydrogen tank
    in a bronze collar, and the instrument box (thermometer and barometer) on its side in a hatch frame with a gauge."""
    m = Parts("balloon", w=256)
    m.box((3, 0, 3), (26, 14, 26), wicker)
    m.box((2, 13.4, 2), (28, 2, 28), lambda face, x, y, w, h: pc.R("reed", 2.8 + (1.2 if face == "top" else 0)))
    # the folded envelope, the net's cords over it
    m.box((5, 15, 5), (22, 9, 22), canvas)
    m.box((8, 23.8, 8), (16, 4, 16), canvas)
    for k, x in enumerate([10, 21]):
        m.box((x, 14.9, 4.6), (1, 14, 1), lambda face, px, py, w, h: pc.R("cord", 4.4), share="balloon cord")
        m.box((4.6, 14.9, x), (1, 14, 1), lambda face, px, py, w, h: pc.R("cord", 4.4), share="balloon cord side")
    m.box((4.5, 27.6, 4.5), (23, 1, 1), lambda face, px, py, w, h: pc.R("cord", 3.8))
    # the fill valve on top: a bronze collar and a steel cock
    m.box((14, 27.6, 14), (4, 2, 4), metal("balloon collar", ramp="bronze"))
    m.box((15, 29.4, 15), (2, 2, 2), metal("balloon cock", ramp="steel"))
    # the instrument box on the basket's front (-z): a steel box in a hatch frame, a gauge, a lamp
    m.box((8, 3, 1.4), (16, 10, 2), metal("balloon box", ramp="steel", base=4.4))
    m.box((9, 4, 0.8), (14, 8, 1), hatch)
    gauge(m, 10, 4.5, 0.8)
    lamp(m, 18, 6, 0.4, "ember", 4.6, "balloon lamp")
    return m.write("hematite", "a wicker basket with its folded red and cream envelope netted on it, a fill valve and an instrument box")


MAKERS = [gravity_rail, gravity_rail_slope, gravimeter, balloon]


if __name__ == "__main__":
    if sys.argv[1:] != ["check"]:
        files = sum((f() for f in MAKERS), [])
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    names = [m.__name__.replace("_", " ") for m in MAKERS]
    bad = check(names)
    print(f"{len(names)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
