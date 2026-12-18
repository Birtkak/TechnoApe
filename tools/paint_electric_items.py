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
    return w


if __name__ == "__main__":
    files = make()
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
