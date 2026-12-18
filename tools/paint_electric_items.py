#!/usr/bin/env python3
"""The Electric age's items as draft clutter models (docs/plans/electric-age.md B): data/models/<name>.toml and .png,
painted boxes at 32 px a metre in tools/paint_clutter.py's style and helpers. Every file goes on data/drafts.txt.

    python -I tools/paint_electric_items.py
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402
from paint_textures import rich_rgb  # noqa: E402

pc.RAMPS.update({"quartz": rich_rgb(40, 0.08, 0.3), "alumina": rich_rgb(45, 0.05, 0.36), "bauxite": rich_rgb(18, 0.6, 0.06),
                 "bakelite": rich_rgb(22, 0.55, -0.06), "silicon": rich_rgb(220, 0.12, 0.04), "board": rich_rgb(140, 0.5, -0.02),
                 "acid": rich_rgb(46, 0.8, 0.1), "chip": rich_rgb(230, 0.1, -0.12), "fluorite": rich_rgb(275, 0.45, 0.04)})
pc.PAL = pc.ramps()
Model, rock, metal, crystal, glinted, ingot, plate = pc.Model, pc.rock, pc.metal, pc.crystal, pc.glinted, pc.ingot, pc.plate


def heap(name, ramp, look, note):
    """A mound of crushed or washed ore, the crushed ores' shape."""
    m = Model(name)
    for k, (at, size, turn) in enumerate([((8, 0, 9), (16, 2, 14), 0), ((10, 2, 10), (12, 2, 11), 25), ((12, 4, 12), (8, 2, 8), 50), ((14, 6, 14), (4, 1, 4), 70)]):
        m.box(at, size, rock(ramp, (name, k)), (0, turn, 0))
    return m.write(look, note, item=0.5)


def battery_tools():
    """[draft] The battery tools: a pack (a dark case, a steel rail, four charge lamps) and three tools in the machine look, a dark bakelite
    housing over a riveted steel motor, the pack clipped under the grip; their working end to +x, as the steam drill's bit."""
    R = pc.R
    steel = lambda key: metal(key, None, "steel")
    iron = lambda key: metal(key, None, "wrought iron")
    shell = lambda face, x, y, w, h: R("bakelite", 2.4 if min(x, w - 1 - x, y, h - 1 - y) == 0 else 3.2)
    lamp = lambda face, x, y, w, h: R("malachite", 6.2)
    w = []

    def pack(m, x, y, z, key):
        m.box((x, y, z), (9, 3, 7), shell, share="pack case")
        m.box((x + 1, y + 3, z + 1.5), (7, 1, 4), iron(key))
        for k in range(3):
            m.box((x + 1.5 + 2.2 * k, y + 1, z - 0.6), (1, 1, 1), lamp, share="pack lamp")

    m = Model("battery pack")
    m.box((8, 0, 10), (16, 8, 12), shell)
    m.box((10, 8, 12), (12, 1, 8), iron("rail"))
    m.box((14, 8.5, 14), (4, 1, 4), metal("contact", None, "copper nugget"))
    for k in range(4):
        m.box((10 + 3.2 * k, 4, 9.4), (2, 2, 1), lamp, share="pack lamp big")
    w += m.write("coal", "a dark case on a steel rail, a copper contact, four green charge lamps", item=0.45)

    m = Model("electric drill", 128)
    pack(m, 7, 0, 12.5, "drill rail")
    m.box((10, 3.9, 14.5), (3, 7, 3), shell)
    m.box((4, 10, 12), (14, 8, 8), shell)
    m.box((5, 9.5, 12.5), (10, 9, 7), steel("drill motor"))
    for k, x in enumerate([6, 13]):
        m.box((x, 9, 11.5), (1, 10, 9), iron(("drill rivets", k)), share="drill band")
    m.box((18, 11, 13), (3, 6, 6), iron("chuck"))
    for k, (x, n) in enumerate([(21, 4), (24, 3), (27, 2)]):
        m.box((x, 14 - n / 2, 16 - n / 2), (3, n, n), steel(("drill bit", k)), (45 * (k % 2), 0, 0))
    w += m.write("hematite", "a dark housing over a riveted steel motor, a chuck and a stepped bit, the pack under the grip", item=0.75)

    m = Model("chainsaw", 128)
    pack(m, 2, 0, 12.5, "saw rail")
    m.box((4, 4, 11), (12, 9, 10), shell)
    m.box((5, 3.5, 12), (9, 10, 8), steel("saw motor"))
    m.box((7, 13, 15), (2, 4, 2), iron("handle post"))
    m.box((6.5, 16.5, 14.75), (11, 2, 2), shell)
    m.box((15, 13, 15), (2, 4, 2), iron("handle post 2"))
    m.box((16, 6, 15), (15, 4, 2), steel("bar"))

    def chain(face, x, y, w, h):
        return R("coal lump", 2.6 if (x + y) % 2 else 1.4)
    m.box((16, 5, 15), (15, 1, 2), chain, share="chain")
    m.box((16, 10, 15), (15, 1, 2), chain, share="chain")
    m.box((30.5, 5.5, 14.75), (1, 5, 2), chain)
    w += m.write("hematite", "a dark body on a riveted motor, a loop handle, a steel bar with its chain, the pack at its back", item=0.8)

    m = Model("angle grinder", 128)
    pack(m, 0, 6, 12.5, "grinder rail")
    m.box((3, 10, 13), (14, 6, 6), shell)
    m.box((9, 9.5, 13.5), (7, 7, 5), steel("grinder motor"))
    m.box((17, 9, 12), (6, 8, 8), iron("gear head"))
    m.box((19, 16.5, 9), (2, 2, 14), shell)
    m.box((14, 5, 10), (12, 1, 12), lambda face, x, y, w, h: R("quartz", 3.0 + (x + y) % 3 * 0.6))
    m.box((14, 6.5, 10), (12, 1, 7), steel("guard"))
    m.box((19, 6, 14.5), (2, 3, 2), iron("spindle"))
    w += m.write("hematite", "a dark barrel on a riveted motor, a gear head, a quartz-grit disc under its guard, a side handle", item=0.75)
    return w


def make():
    w = []
    for name, ramp, look in [("copper concentrate", "copper nugget", "chalcopyrite"), ("tin concentrate", "tin pebble", "cassiterite"),
                             ("iron concentrate", "iron pebble", "hematite"), ("lead concentrate", "lead pebble", "galena"),
                             ("crushed bauxite", "bauxite", "bauxite"), ("alumina", "alumina", "gypsum"), ("quartz", "quartz", "quartzite"),
                             ("crushed fluorite", "fluorite", "fluorite"), ("cryolite", "alumina", "gypsum")]:
        w += heap(name, ramp, look, "a mound of it")
    w += plate("lead", "lead pebble", "lead")
    w += ingot("aluminium", "tin", "tin") + plate("aluminium", "tin", "tin")
    m = Model("sulfuric acid")  # a glass jar of amber acid, a lead stopper
    m.box((11, 0, 11), (10, 12, 10), rock("acid", "jar"))
    m.box((13, 12, 13), (6, 2, 6), metal("stopper", None, "lead pebble"))
    w += m.write("acid r5", "a jar of acid, stoppered", item=0.5)
    m = Model("plastic")  # two brown sheets
    m.box((7, 0, 9), (18, 1, 14), rock("bakelite", "sheet"))
    m.box((8, 1, 10), (16, 1, 12), rock("bakelite", "sheet 2"), (0, 8, 0))
    w += m.write("planks", "two brown sheets of Bakelite", item=0.4)
    m = Model("silicon boule")  # a grey crystal lying down, its cone to one end
    m.box((4, 0, 12), (20, 8, 8), metal("boule", None, "silicon"))
    m.box((24, 1, 13), (4, 6, 6), metal("cone", None, "silicon"))
    w += m.write("anorthosite", "a long grey crystal, its cone at one end", item=0.6)
    m = Model("silicon wafer")  # a thin mirror disc, drawn as two crossed squares
    m.box((8, 0, 8), (16, 1, 16), metal("wafer", None, "silicon"))
    m.box((6, 0.1, 10), (20, 1, 12), metal("wafer 2", None, "silicon"))
    w += m.write("anorthosite", "a thin round wafer", item=0.4)
    m = Model("chip")  # a black body, its silver legs
    m.box((11, 1, 13), (10, 2, 6), rock("chip", "body"))
    for k in range(4):
        for z in (12, 19):
            m.box((12 + 2.5 * k, 0, z), (1, 1, 1), metal("leg", None, "steel"), share="leg")
    w += m.write("coal", "a black chip on silver legs", item=0.3)
    m = Model("circuit board", 128)  # a green board, copper traces and pads
    m.box((5, 0, 8), (22, 1, 16), rock("board", "board"))
    for k in range(3):
        m.box((7, 1, 11 + 4 * k), (18, 1, 1), metal(("trace", k), None, "copper nugget"), share="trace")
    w += m.write("board r4", "a green board with copper traces", item=0.5)
    m = Model("memory")  # a green stick with a row of chips
    m.box((4, 0, 13), (24, 1, 6), rock("board", "stick"))
    for k in range(3):
        m.box((6 + 7 * k, 1, 14), (5, 1, 4), rock("chip", "mem"), share="mem")
    w += m.write("board r4", "a green stick with three chips on it", item=0.5)
    m = Model("aluminium case", 128)  # a light box with a lid's seam
    m.box((7, 0, 7), (18, 12, 18), metal("case", None, "tin"))
    m.box((7, 12, 7), (18, 1, 18), metal("lid", None, "tin"))
    w += m.write("tin", "a light metal box", item=0.6)
    m = Model("aluminium wire")  # copper's coil (paint_clutter's wire) in aluminium's grey
    for k in range(8):
        a = pc.math.radians(45 * k)
        m.box((16 + 7 * pc.math.sin(a) - 3.5, 0.05 * (k % 2), 16 + 7 * pc.math.cos(a) - 2), (7, 4, 4), rock("tin", ("wound", k % 2)), (0, 45 * k, 0), share=f"wound {k % 2}")
    for k, x in enumerate([6.5, 20.5]):
        m.box((x, 0, 15), (5, 5, 2), metal(("tie", k), None, "wrought iron"))
    w += m.write("tin", "a coil of aluminium wire, tied twice", item=0.5)
    w += battery_tools()
    return w


if __name__ == "__main__":
    files = make()
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
