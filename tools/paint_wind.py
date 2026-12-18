#!/usr/bin/env python3
"""The windmill blade and the bearing's painting ([draft], progression.md's Big power; `server::wind`): a slim aerofoil panel of aluminium across its cell, thin as
a glass pane, in the machine look of ADR 0477 (tools/paint_machines.py's metal). 32 px a metre; the panel lies across the model's z (the
grid's i), as the pane does. Every file goes on data/drafts.txt.

    python -I tools/paint_wind.py          (writes the model; `check` only checks it)
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_machines as pm  # noqa: E402
from paint_machines import Parts, metal, pc  # noqa: E402
from paint_electric import check  # noqa: E402

DATA = pm.DATA


def skin(face, x, y, w, h):
    """White-painted aluminium, a shade toward its trailing edge."""
    return pc.R("tin", 6.9 if x < w * 0.7 else 6.2)


def windmill_blade():
    """A blade's metre: a thin skin 3 px thick across the cell, a rounded leading edge along its left side and a steel spar inside."""
    m = Parts("windmill blade")
    m.box((4, 0, 14.5), (26, 32, 3), skin)
    m.box((1, 0, 14), (3, 32, 4), lambda face, x, y, w, h: pc.R("tin", 7.0))
    m.box((10, 0.5, 13.5), (4, 31, 1), metal("blade spar", ramp="steel"))
    return m.write("tin", "a slim aerofoil panel of white aluminium, a rounded leading edge and a steel spar")


def textures():
    """The bearing's painting, 16 px a face, in the palette's colours: a riveted casing's hatch frame (ADR 0477's look) round a bronze
    bearing ring with the dark bore of its axle."""
    from PIL import Image
    from paint_clutter import rgb
    from paint_machines import hatch

    def bearing(x, y):
        r = ((x - 7.5) ** 2 + (y - 7.5) ** 2) ** 0.5
        if r < 2.0:
            return pc.R("coal lump", 0.6)
        if r < 5.0:
            return pc.R("copper nugget", 5.6 if (x + y) % 3 else 4.4)
        return hatch("side", x * 2, y * 2, 32, 32)
    img = Image.new("RGBA", (16, 16))
    for y in range(16):
        for x in range(16):
            img.putpixel((x, y), rgb(bearing(x, y)))
    img.save(DATA / "textures" / "windmill bearing.png")
    return ["data/textures/windmill bearing.png"]


if __name__ == "__main__":
    names = ["windmill blade"]
    if sys.argv[1:] != ["check"]:
        files = windmill_blade() + textures()
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    bad = check(names)
    print(f"{len(names)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
