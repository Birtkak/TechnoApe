#!/usr/bin/env python3
"""The air and the rock worked ([draft], engine::instruments): the weather station, the drill head, the geothermal well head and the air
liquefier, in the machine look of ADR 0477 (tools/paint_machines.py's casing, hatch frame, metal and lamps; tools/paint_electric.py's lamps,
glands and gauges). 32 px a metre; a machine's front is -z; an axle's machine is drawn along x. Every file goes on data/drafts.txt.

    python -I tools/paint_air.py          (writes the four models; `check` only checks them)
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_machines as pm  # noqa: E402
from paint_machines import CASING_TONES, Parts, about, casing, dial, disc, hatch, metal, pc, tone, working  # noqa: E402
from paint_electric import check, dark, gauge, gland, glass, grille, lamp, plain  # noqa: E402

DATA = pm.DATA


def weather_station():
    """A steel mast on a riveted instrument box: in the box's hatch a barometer's dial and a smog meter's glass tube over a lamp; on its top a
    copper rain gauge's funnel; up the mast a bronze wind vane with its tail and over it three cups on arms that spin in the wind."""
    m = Parts("weather station", w=256)
    steel = lambda key, base=None: metal(("station", key), ramp="steel", base=base)
    m.box((4, 0, 4), (24, 2, 24), steel("foot", 3.4))
    m.box((6, 1.9, 8), (20, 16, 16), casing)
    m.box((7, 3, 7.2), (18, 14, 1), hatch)
    m.box((8.5, 7, 6.6), (8, 8, 1), metal("station barometer", ramp="bronze"), sides={"-z": dial, "+z": dial})
    # the smog meter: a glass tube with a grey column over a small lamp
    m.box((19, 6, 6.6), (4, 9, 1), lambda face, x, y, w, h: pc.R("glint", 6.5) if x in (0, w - 1) else pc.R("coal lump", 2.0 + 2.0 * (y > h // 2)))
    lamp(m, 19.1, 3.4, 6.4, "gold nugget", 5.8, "station lamp")
    m.box((12, 15.6, 6.8), (8, 1, 1), metal("station plate", ramp="gold nugget", base=4.6))
    gland(m, 13.5, 4, 24.4 + 3.4, "station gland")
    # the rain gauge: a copper can, its funnel's lip wider
    m.box((20, 17.8, 17), (5, 6, 5), metal("rain can", ramp="copper nugget", base=4.6))
    m.box((19.5, 23.6, 16.5), (6, 1, 6), metal("rain lip", ramp="copper nugget", base=5.6))
    m.box((20.5, 23.8, 17.5), (4, 1, 4), lambda face, x, y, w, h: pc.R("coal lump", 0.8))
    # the mast
    m.box((14.5, 17.8, 14.5), (3, 32, 3), steel("mast", 4.6))
    m.box((14, 24, 14), (4, 1, 4), steel("mast collar", 5.2))
    # the vane: an arrow on the mast, its tail a fin
    m.box((5, 42, 15.5), (22, 1, 1), metal("vane", ramp="bronze", base=4.6))
    m.box((3.5, 41, 15.2), (3, 3, 2), metal("vane head", ramp="bronze", base=5.4))
    m.box((23, 40, 15.7), (6, 5, 1), metal("vane fin", ramp="bronze", base=4.0))
    # the cups: a hub and three arms with a cup on each, turning about the mast
    m.part("cups", [16 / 32 * 4, 49 / 32 * 4, 16 / 32 * 4])
    m.box((15, 48.5, 15), (2, 2, 2), steel("cup hub", 5.6))
    for k in range(3):
        a = math.radians(120 * k)
        cx, cz = 16 + 7 * math.cos(a), 16 + 7 * math.sin(a)
        m.box((16, 49, 15.6), (7, 1, 1), steel(("cup arm", k), 5.0), (0, -120 * k, 0), share="cup arm")
        m.box((cx - 1.5, 47.8, cz - 1.5), (3, 3, 3), metal(("cup", k), ramp="copper nugget", base=5.0), share="cup")
    return m.write("copper", "a weather station: an instrument box with a barometer and a smog tube, a rain gauge, a mast with a vane and spinning cups",
                   more=working(about("y", "cups", 1.5), 1.5).replace("its shaft does", "the wind blows"))


def drill_head():
    """A rotary rig a block across: a riveted casing on skids, its hatch with a gauge and a lamp; on its top a bronze gear case and the kelly,
    a square steel stem, turning down through a chuck into the ground; a shaft stub on each side for the line that drives it."""
    m = Parts("drill head", w=256)
    iron = lambda key, base=None: metal(("drill", key), ramp="wrought iron", base=base)
    for k, x in enumerate([2, 26]):
        m.box((x, 0, 1), (4, 3, 30), iron("skid", 3.4), share="drill skid")
    m.box((3, 2.9, 4), (26, 18, 24), casing)
    m.box((5, 4.5, 3.2), (22, 14, 1), hatch)
    gauge(m, 7, 9, 3.2)
    lamp(m, 20, 11, 3, "gold nugget", 5.8, "drill lamp")
    for k, x in enumerate([0, 29]):
        m.box((x, 11.5, 13.5), (3, 5, 5), iron(("drill stub", k), 4.6), share="drill stub")
    m.box((9, 20.8, 10), (14, 6, 12), metal("drill gears", ramp="bronze", base=4.0))
    # the kelly: a square stem through the gear case, down into the hole under it
    m.part("kelly", [2, 0, 2])
    m.box((14, -8, 14), (4, 40, 4), metal("kelly", ramp="steel", base=5.0))
    m.box((12.5, 27, 12.5), (7, 2, 7), metal("swivel", ramp="steel", base=4.0))
    m.box((13, -9, 13), (6, 2, 6), lambda face, x, y, w, h: tone("steel", 6.0 if (x + y) % 2 else 3.6))
    return m.write("hematite", "a rotary drill rig: a riveted casing on skids, a bronze gear case and a square steel kelly turning down into the bore",
                   more=working(about("y", "kelly", 2.0), 2.0))


def well_head():
    """A geothermal well head: a flanged steel spool on the bore's casing, a stack of two gate valves with red handwheels, a pressure gauge
    on a goose neck, a lagged steam line out to the engine at its side: a riveted casing with the crank's flywheel on the axle along x."""
    m = Parts("well head", w=256)
    steel = lambda key, base=None: metal(("well", key), ramp="steel", base=base)
    m.box((1, 0, 1), (30, 2, 30), steel("base", 3.2))
    # the spool and valves at the front half
    for k, (y, h) in enumerate([(2.5, 2), (10, 2), (17, 2), (24, 2)]):
        m.box((5, y - 0.5, 3), (12, h, 12), steel(("flange", k), 4.8), share="well flange")
    m.box((7, 2.1, 5), (8, 24, 8), steel("spool", 4.2))
    for k, y in enumerate([12.5, 19.5]):
        m.box((14.5, y, 7.5), (5, 3, 3), steel(("valve stem", k), 5.0), share="valve stem")
        disc(m, 19.5, 1, 7, lambda face, x, y, w, h: pc.R("ember", 3.2 if (x + y) % 3 else 4.6), (y + 1.5, 9), ("handwheel", k))
    m.box((8.5, 26, 6.5), (5, 4, 5), steel("cap", 5.2))
    gauge(m, 2, 22, 5.5)
    m.box((4.5, 20, 7.5), (3, 1, 1), steel("goose neck", 4.6))
    # the steam line, lagged, over to the engine
    m.box((15, 21, 6.5), (8, 3, 3), lambda face, x, y, w, h: pc.R("fat", 5.6 if (x // 2) % 2 else 4.4))
    # the engine: a riveted casing at the back with its axle along x, a flywheel on it, its shaft through
    m.box((2, 2, 16), (28, 18, 14), casing)
    m.box((4, 4, 29.2), (24, 14, 1), hatch)
    m.box((22, 20, 19), (6, 6, 6), metal("steam chest", ramp="bronze", base=4.4))
    gland(m, 10, 8, 30.6 + 3.4, "well gland")
    m.part("shaft", [4, 2, 23 / 8])
    m.box((0, 14.5, 21.5), (32, 3, 3), metal("well shaft", ramp="steel"))
    m.box((0.02, 14.5, 21.5), (32, 3, 3), metal("well shaft", ramp="steel"), (45, 0, 0))
    disc(m, 27, 2, 20, lambda face, x, y, w, h: tone("wrought iron", 4.6 if (x + y) % 5 else 5.6), (16, 23), "flywheel")
    return m.write("hematite", "a geothermal well head: a flanged spool with two red-wheeled valves and a gauge, a lagged steam line to an engine with a flywheel",
                   more=working(about("x", "shaft"), 4.0, 'sound = "dynamo.hum"\n').replace("its shaft does", "the well raises steam"))


def air_liquefier():
    """A tall cold box over a compressor: at its foot a riveted casing with the motor's windings, a grille and a gland; on it the
    aluminium-clad, frost-white rectification column with three tank taps (nitrogen, oxygen, argon) in their colours and a gauge; copper
    heat exchanger coils up its side, lamps for its power."""
    m = Parts("air liquefier", w=256)
    alu = lambda key, base=None: metal(("liquefier", key), ramp="tin", base=base)
    m.box((1, 0, 1), (30, 2, 30), metal("liquefier plinth", ramp="steel", base=3.2))
    m.box((2, 1.9, 2), (28, 14, 28), casing)
    m.box((4, 3.5, 1.2), (24, 11, 1), hatch)
    m.box((6, 5, 1), (12, 8, 1), grille)
    lamp(m, 21, 9, 0.6, "glaze green", 5.6, "liquefier lamp")
    lamp(m, 21, 4.5, 0.6, "gold nugget", 5.8, "liquefier lamp 2")
    gland(m, 24, 4, 30.8 + 3.4, "liquefier gland")

    def frost(face, x, y, w, h):
        return pc.R("glint", 6.4 + 0.6 * ((x * 7 + y * 3) % 5 == 0)) if (x + 2 * y) % 9 else pc.R("tin", 6.0)
    m.box((7, 15.8, 7), (18, 30, 18), frost)
    for k, y in enumerate([16, 30, 45]):
        m.box((6.5, y, 6.5), (19, 2, 19), alu(("band", k), 5.4), share="liquefier band")
    # the copper coils up its +x side
    for k in range(6):
        m.box((25.2, 18.5 + 4 * k, 9), (2, 2, 14), metal(("coil", k), ramp="copper nugget", base=4.6), share="liquefier coil")
    m.box((25.6, 17.5, 22.5), (1, 22, 1), metal("coil riser", ramp="copper nugget", base=5.0))
    # the three taps on its front, each in its liquid's colour
    for k, (y, col) in enumerate([(20, ("glint", 6.6)), (27, ("glaze green", 3.0)), (34, ("fat", 6.0))]):
        m.box((12, y, 5.4), (8, 3, 2), alu(("tap", k), 4.6), share="liquefier tap")
        m.box((14.5, y + 0.5, 4.4), (3, 2, 1), lambda face, x, yy, w, h, c=col: pc.R(*c), share=("tap glass", k))
    gauge(m, 19, 38, 6.8)
    m.box((14, 45.8, 14), (4, 4, 4), alu("vent", 4.0))
    more = """
[[point]]
name = "frost"
part = "body"
at = [2, 4, 0.8]

[[state]]
name = "working"
light = { point = "frost", colour = "lamp", strength = 0.15 }
sound = "dynamo.hum"
"""
    return m.write("tin", "an air liquefier: a frost-white column over a riveted compressor, copper coils up its side and three tank taps", more=more)


MAKERS = [weather_station, drill_head, well_head, air_liquefier]


if __name__ == "__main__":
    if sys.argv[1:] != ["check"]:
        files = sum((f() for f in MAKERS), [])
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    names = ["weather station", "drill head", "well head", "air liquefier"]
    bad = check(names)
    print(f"{len(names)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
