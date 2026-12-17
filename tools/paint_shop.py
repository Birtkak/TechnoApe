#!/usr/bin/env python3
"""Welding, the machine shop and the great-current multiblocks (steps 4 and 7 of the Electric age, ADR 0506), in the machine look of
ADR 0477: tools/paint_machines.py's casing, hatch frame, metal and lamps, tools/paint_electric.py's lamps, glands and gauges. A machine's
front is -z; an axle's part is drawn along x and turned a quarter, as the wooden shaft. A multiblock's heart draws its interface on its front
and what stands on the whole machine's roof (as the steel boiler's chimney); its walls are casing blocks of their own. Every file goes on
data/drafts.txt.

    python -I tools/paint_shop.py          (writes the models; `check` only checks them)
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_electric as pe  # noqa: E402
import paint_machines as pm  # noqa: E402
from paint_electric import WIRE, dark, gauge, gland, grille, insulator, lamp, plain, round_  # noqa: E402
from paint_machines import CASING_TONES, Parts, about, casing, coupling, faces, hatch, metal, pc, windings, working  # noqa: E402

DATA = pm.DATA
steel = lambda key, base=None: metal(("shop", key), ramp="steel", base=base)


def arc_glow(face, x, y, w, h):
    return pc.R("glint", 7.0 if (x + y) % 3 else 6.2)


def front(m, lit_ramp="glaze green"):
    """A casing cube with the hatch frame on its front, as every machine of ADR 0477."""
    m.box((0, 0, 0), (32, 32, 32), casing)
    m.box((2, 2, -1), (28, 28, 1), hatch)


def arc_welder():
    """A squat riveted transformer cabinet: in its hatch a big current dial, two lamps and the gland; on its top a coil of thick black
    leads, the earth clamp and the holder with its rod, and a dark glass visor hanging off its side."""
    m = Parts("arc welder", w=256)
    m.box((1, 0, 1), (30, 3, 30), steel("plinth", 3.2))
    m.box((2, 2.9, 2), (28, 22, 28), casing)
    m.box((4, 5, 1.1), (24, 17, 1), hatch)
    m.box((7, 10, 0.4), (10, 10, 1), metal("welder dial", ramp="bronze"), sides={"-z": pm.dial, "+z": pm.dial})
    lamp(m, 19, 15, 0.6, "glaze green", 5.4, "welder on")
    lamp(m, 19, 9.5, 0.6, "ember", 4.8, "welder arc")
    gland(m, 23, 6, 1.1)
    for k, x in enumerate([4, 18]):
        m.box((x, 24.8, 6), (10, 1, 20), grille, share="welder vent")
    # the leads coiled on top, the holder and the earth clamp
    round_(m, "y", 25.5, 3, 12, dark, (20, 21), "welder coil")
    round_(m, "y", 28.3, 3, 10, dark, (20, 21), "welder coil two")
    m.box((6.3, 25.6, 20), (8, 3, 3), metal("welder holder", ramp="bronze"))
    m.box((2.5, 26.4, 21), (4, 1, 1), lambda face, x, y, w, h: pc.R("coal lump", 2.0))
    m.box((8, 25.6, 26), (5, 2, 4), steel("welder clamp", 4.8))
    # the visor on its +x side
    m.box((30, 8, 10), (1, 12, 10), lambda face, x, y, w, h: pc.R("coal lump", 1.0 if 2 < y < 8 and 1 < x < 8 else 2.2))
    more = """
[[point]]
name = "rod"
part = "body"
at = [0.6, 3.4, 2.7]

[[state]]
name = "working"
effects = [{ effect = "sparks", point = "rod" }]
light = { point = "rod", colour = "lamp", strength = 1.2 }
sound = "dynamo.hum"
"""
    return m.write("hematite", "a riveted transformer cabinet, a current dial in its hatch, coiled leads, holder and clamp on top", more=more)


def welded_pressure_tank():
    """The pressure tank's shape (ADR 0421) in welded steel: a round drum with smooth domed ends, a bright weld bead round each seam, and a
    flanged nozzle on every face, since pipes join it on any."""
    m = Parts("welded pressure tank", w=256)
    drum = plain("steel", 4.6)
    bead = lambda face, x, y, w, h: pc.R("tin", 6.0 if (x + y) % 2 else 5.2)
    round_(m, "x", 3, 26, 26, drum, (16, 16), "welded drum")
    for k, x in enumerate([2, 28.6]):
        round_(m, "x", x, 1, 22, plain("steel", 5.2), (16, 16), "welded end")
    for k, x in enumerate([5, 15.5, 26]):
        round_(m, "x", x, 1, 28, bead, (16, 16), "welded bead")
    for face, at, size in [("-z", (13, 13, 0), (6, 6, 2)), ("+z", (13, 13, 30), (6, 6, 2)), ("top", (13, 30, 13), (6, 2, 6)),
                           ("bottom", (13, 0, 13), (6, 2, 6)), ("-x", (0, 13, 13), (2, 6, 6)), ("+x", (30, 13, 13), (2, 6, 6))]:
        m.box(at, size, metal(("welded flange", face), ramp="bronze"))
    m.box((22, 25, 4), (4, 4, 1), metal("welded plate", ramp="gold nugget", base=4.6))
    return m.write("copper", "a welded steel drum, a bright bead round every seam, a bronze flange on every face")


def lathe():
    """A long cast bed on two cabinet legs; a headstock with its motor and gears at the left, the chuck and a steel bar between it and the
    tailstock turning while it works; the carriage and its cutter, a lamp and a gland on the headstock's front."""
    m = Parts("lathe", w=256)
    green = lambda key, base=3.4: metal(("lathe", key), ramp="glaze green", base=base)
    for k, x in enumerate([2, 22]):
        m.box((x, 0, 6), (8, 14, 20), casing, share="lathe leg")
        m.box((x + 1, 2, 5.2), (6, 10, 1), hatch, share="lathe leg hatch")
    m.box((1, 13.8, 7), (30, 4, 18), green("bed"))
    m.box((1.2, 17.6, 8), (9, 11, 16), green("headstock", 3.8))
    m.box((10.2, 17.8, 18), (3, 9, 5), windings("lathe motor"))
    lamp(m, 3, 22, 7.4, "glaze green", 5.4, "lathe on")
    gland(m, 3, 18.5, 7.4)
    m.box((24, 17.6, 11), (6, 9, 10), green("tailstock", 3.8))
    m.box((14, 17.6, 9), (6, 3, 14), steel("carriage", 4.4))
    m.box((16, 20.4, 12), (2, 2, 4), lambda face, x, y, w, h: pc.R("gold nugget", 5.4))
    m.part("spindle", [4, 6, 4])
    round_(m, "x", 9.8, 3, 9, steel("chuck", 4.8), (24, 16), "lathe chuck")
    round_(m, "x", 12.6, 11, 4, plain("steel", 5.8), (24, 16), "lathe bar")
    return m.write("hematite", "a green cast bed on riveted legs, a headstock and motor, a steel bar turning in its chuck under the cutter",
                   more=working(about("x", "spindle", 1.0), 1.0, 'sound = "dynamo.hum"\n').replace("its shaft does", WIRE))


def milling_machine():
    """An upright column on a riveted base: its knee and table with a steel plate clamped on it, the spindle head over it with a toothed
    cutter turning while it works, its motor on the back of the column; a lamp and a gland in the base's hatch."""
    m = Parts("milling machine", w=256)
    green = lambda key, base=3.4: metal(("mill", key), ramp="glaze green", base=base)
    m.box((2, 0, 2), (28, 10, 28), casing)
    m.box((4, 2, 1.1), (24, 6, 1), hatch)
    lamp(m, 6, 3, 0.6, "glaze green", 5.4, "mill on")
    gland(m, 22, 2.5, 1.1)
    m.box((9, 9.8, 20), (14, 30, 9), green("column"))
    m.box((12, 26, 28.8), (8, 8, 3), windings("mill motor"))
    m.box((7, 9.8, 6), (18, 5, 14), green("knee", 3.8))
    m.box((4, 14.6, 7), (24, 2, 12), steel("table", 4.4))
    m.box((10, 16.4, 9), (12, 1, 8), plain("steel", 5.4))
    m.box((10, 34, 6), (12, 6, 15), green("head", 3.8))
    m.part("cutter", [4, 4, 3.125])
    round_(m, "y", 23, 11, 3, plain("steel", 5.6), (16, 12.5), "mill arbor")
    round_(m, "y", 18, 5, 7, lambda face, x, y, w, h: pc.R("gold nugget", 5.0 + (x + y) % 2), (16, 12.5), "mill teeth")
    return m.write("hematite", "a green column on a riveted base, a table with a plate clamped on it, a toothed cutter turning over it",
                   more=working(about("y", "cutter", 1.0), 1.0, 'sound = "dynamo.hum"\n').replace("its shaft does", WIRE))


def steel_shaft():
    """A round steel shaft along x, bright where it was turned, in a ball bearing's dark housing at each end, a coupling flange where it
    joins the next."""
    m = Parts("steel shaft", turn=[0, -90, 0])
    m.part("shaft", [4, 4, 4])
    round_(m, "x", 0, 32, 6, lambda face, x, y, w, h: pc.R("tin", 6.0 if y % 3 == 0 else 5.2), (16, 16), "steel shaft bar")
    for k, x in enumerate([2, 27]):
        m.box((x, 11, 11), (3, 10, 10), metal(("steel bearing", k), ramp="steel", base=3.0), share="steel bearing")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("steel coupling", side))
    return m.write("hematite", "a bright turned steel shaft in two ball bearing housings, a coupling at each end", more=pm.TURNING % (("shaft",) * 5))


def interface(m, name, hot):
    """A great-current machine's interface (ADR 0455): its front in a hatch's frame, a big ammeter, its lamps (red placed, green formed),
    a viewport onto its melt (dark, or glowing once `hot`), and two copper bus studs on insulators."""
    m.box((0, 0, 0), (32, 32, 32), casing)
    m.box((2, 2, -1), (28, 28, 1), hatch)
    m.box((5, 5, -1.6), (12, 9, 1), lambda face, x, y, w, h: CASING_TONES["d"])
    melt = (lambda face, x, y, w, h: pc.R("ember", 6.8 if 2 < x < w - 3 and 1 < y < h - 2 else 5.6)) if hot else (lambda face, x, y, w, h: pc.R("coal lump", 1.4))
    m.box((6, 6, -2.2), (10, 7, 1), melt)
    m.box((5, 17, -2), (10, 10, 1), metal((name, "dial"), ramp="bronze"), sides={"-z": pm.dial, "+z": pm.dial})
    for k in range(2):
        lit = hot == (k == 1)
        ramp, t = (("glaze green", 5.5) if hot else ("ember", 4.4)) if lit else ("coal lump", 1.6)
        lamp(m, 19, 21 - 5 * k, -1.4, ramp, t, (name, "lamp", k))
    for k, x in enumerate([19, 24.5]):
        m.box((x, 5, -2.2), (4, 6, 1), metal((name, "bus", k), ramp="native copper"), share=(name, "bus stud"))


def aluminium_smelter_interface():
    m = Parts("aluminium smelter interface", w=256)
    interface(m, "smelter", False)
    return m.write("hematite", "a riveted steel block, a dark viewport, an ammeter, two lamps and copper bus studs in the frame on its front")


def aluminium_smelter():
    """The formed smelter's heart: its interface glowing, and on the pot line's roof (two blocks up, over the heart's column) the anode
    beam, a copper bus on two steel posts, four carbon anodes down into the pot's hood and the crust breaker's air cylinder."""
    m = Parts("aluminium smelter", w=256)
    interface(m, "smelter", True)
    for k, z in enumerate([8, 92]):
        m.box((14, 63.8, z), (4, 16, 4), steel(("smelter post", k), 3.6), share="smelter post")
    m.box((13, 79.6, 6), (6, 4, 92), metal("smelter beam", ramp="native copper"))
    for k in range(4):
        z = 18 + 20 * k
        m.box((15, 66, z), (2, 14, 2), metal(("smelter rod", k), ramp="native copper", base=4.0), share="smelter rod")
        m.box((11, 63.8, z - 3), (10, 3, 8), lambda face, x, y, w, h: pc.R("coal lump", 1.4 + (0.6 if face == "top" else 0)), share="smelter anode")
    m.box((22, 63.8, 50), (5, 12, 5), steel("breaker", 4.6))
    insulator(m, 13.5, 83.4, 44, ("smelter beam", 0))
    more = """
[[point]]
name = "melt"
part = "body"
at = [1.4, 1.2, -0.3]

[[point]]
name = "roof"
part = "body"
at = [2, 8.2, 6]

[[state]]
name = "working"
effects = [{ effect = "smoke", point = "roof" }]
light = { point = "melt", colour = "lamp", strength = 0.8 }
sound = "dynamo.hum"
"""
    return m.write("hematite", "the interface glowing, and on the pot line's roof a copper anode beam on posts, four carbon anodes", more=more)


def arc_furnace_interface():
    m = Parts("arc furnace interface", w=256)
    interface(m, "arc", False)
    return m.write("hematite", "a riveted steel block, a dark viewport, an ammeter, two lamps and copper bus studs in the frame on its front")


def arc_furnace():
    """The formed arc furnace's heart (ADR 0506): its interface glowing, and on its roof (two blocks up, over the middle of the 3 by 3) a
    brick roof ring, three graphite electrodes in copper clamps on arms from a steel mast at the back."""
    m = Parts("arc furnace", w=256)
    interface(m, "arc", True)
    mid = (16, 48)
    round_(m, "y", 63.8, 3, 40, pm.bricks("arc roof"), mid, "arc roof")
    round_(m, "y", 63.6, 1, 44, lambda face, x, y, w, h: pc.R("ember", 6.2), mid, "arc seam")
    m.box((14, 63.8, 84), (4, 40, 4), steel("arc mast", 4.2))
    for k, (x, z) in enumerate([(9, 42), (23, 42), (16, 54)]):
        m.box((x - 1.5, 66, z - 1.5), (3, 26, 3), lambda face, px, py, w, h: pc.R("coal lump", 1.2 + (0.8 if px == 0 else 0) + (2.0 if face == "top" else 0)), share="arc electrode")
        m.box((x - 2.5, 84 + 3 * k, z - 2.5), (5, 3, 5), metal(("arc clamp", k), ramp="native copper"), share="arc clamp")
        m.box((x - 1, 85.5 + 3 * k, z), (2, 2, 86 - z), steel(("arc arm", k), 4.4))
    insulator(m, 14.3, 103.6, 84.3, ("arc mast", 0))
    more = """
[[point]]
name = "arc"
part = "body"
at = [1.4, 1.2, -0.3]

[[point]]
name = "top"
part = "body"
at = [2, 8.4, 6]

[[state]]
name = "lit"
light = { point = "arc", colour = "lamp", strength = 1.0 }
sound = "furnace.burn"

[[state]]
name = "working"
effects = [{ effect = "sparks", point = "top" }]
light = { point = "arc", colour = "lamp", strength = 1.4 }
sound = "furnace.burn"
"""
    return m.write("copper", "the interface glowing, and on the roof three graphite electrodes in copper clamps on arms from a mast", more=more)


def parts():
    """The machine shop's parts as items (tools/paint_clutter.py's clutter models): a ball bearing, a true shaft, a cut gear."""
    cm = pc.metal
    w = []
    m = pc.Model("ball bearing", 256)  # two steel rings, a dark row of balls between them
    round_(m, "y", 0, 3, 14, cm("race", None, "steel"), (16, 16), "outer race")
    round_(m, "y", 0.1, 3, 10, lambda face, x, y, w_, h: pc.R("coal lump", 2.0), (16, 16), "balls")
    round_(m, "y", 0.2, 3, 6, cm("inner", None, "steel"), (16, 16), "inner race")
    w += m.write("steel", "a ball bearing: two steel races, balls between them", item=0.4)
    m = pc.Model("true shaft", 256)  # a bright round bar lying down
    round_(m, "x", 2, 28, 5, cm("bar", None, "steel"), (3, 16), "bar")
    w += m.write("steel", "a bright steel bar turned true", item=0.6)
    m = pc.Model("cut gear", 256)  # a steel disc and its teeth, a bore
    round_(m, "y", 0, 3, 14, cm("disc", None, "steel"), (16, 16), "disc")
    for k in range(8):
        m.box((15, 0.1, 6.5), (2, 3, 3), cm("tooth", None, "steel"), (0, 45 * k, 0), share="tooth")
    m.box((15, 3.1, 15), (2, 1, 2), lambda face, x, y, w_, h: pc.R("coal lump", 1.0))
    w += m.write("steel", "a steel gear, eight teeth cut round it", item=0.4)
    m = pc.Model("welded plate", 256)  # two plates edge to edge, a bright bead along the seam
    for k, x in enumerate([5, 16]):
        m.box((x, 0, 8), (11, 1, 16), cm(("welded half", k), None, "steel"), share="welded half")
    m.box((15.5, 0.4, 8.5), (1, 1, 15), lambda face, x, y, w_, h: pc.R("tin", 6.2 if (x + y) % 2 else 5.4))
    w += m.write("steel", "two steel plates joined by a bright weld bead", item=0.4)
    return w


MAKERS = [arc_welder, welded_pressure_tank, lathe, milling_machine, steel_shaft, aluminium_smelter_interface, aluminium_smelter,
          arc_furnace_interface, arc_furnace]
NAMES = ["arc welder", "welded pressure tank", "lathe", "milling machine", "steel shaft", "aluminium smelter interface", "aluminium smelter",
         "arc furnace interface", "arc furnace"]

if __name__ == "__main__":
    if sys.argv[1:] != ["check"]:
        files = sum((f() for f in MAKERS), []) + parts()
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    bad = pe.check(NAMES)
    print(f"{len(NAMES)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
