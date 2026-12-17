#!/usr/bin/env python3
"""The sky's things ([draft] the star telescope, [draft] the meteorite falls): the star telescope and the nickel-iron battery, in the machine
look of ADR 0477 (tools/paint_machines.py's metal, frame and pixels of two) at 32 px a metre. Every file goes on data/drafts.txt.

    python -I tools/paint_sky.py          (writes the models; `check` only checks them)
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_machines as pm  # noqa: E402
from paint_machines import Parts, hatch, metal, pc, tone, wood  # noqa: E402
from paint_electric import check, gland, glow  # noqa: E402

DATA = pm.DATA


def lens(face, x, y, w, h):
    """An objective's glass seen end on: deep blue, a ring of glint at its rim and a spark off its middle."""
    if face in ("top", "bottom") or min(x, w - 1 - x, y, h - 1 - y) == 0:
        return pc.R("bronze", 5.4)
    return pc.R("glint", 7) if (x, y) == (w // 2 - 1, h // 2 - 1) else pc.R("water", 2.4 + 0.6 * (x + y) / (w + h))


def star_telescope():
    """A brass refractor on a wooden tripod: three splayed oak legs and a spreader under a bronze head; on it a fork mount holding the
    long tube tipped up at the sky, a dew cap and the objective's glass at its far end, the eyepiece and focus knob at its near one, a
    small finder scope along its top. The tube leaves its cell, as it may (models may leave their block)."""
    m = Parts("star telescope", w=256)
    brass = lambda key, base=None: metal(("scope", key), ramp="bronze", base=base)
    # the tripod: three legs from the head's foot at (16, 20, 16) out to the ground, each a turned bar
    for k, (x, z, rx, rz) in enumerate([(5.5, 16, 0, 24), (21.5, 10, -20, -12), (21.5, 22, 20, -12)]):
        m.box((x, 0, z - 1), (3, 21, 2), wood(("scope leg", k)), (rx, 0, rz), share="scope leg")
    m.box((10, 7, 10), (12, 1, 12), wood("scope spreader"))
    m.box((12, 19.5, 12), (8, 3, 8), brass("head", 4.6))
    # the fork mount and its axle
    m.box((15, 22.4, 15), (2, 4, 2), brass("post", 3.8))
    for k, z in enumerate([11.5, 18.5]):
        m.box((14, 25, z), (4, 7, 2), brass("fork", 4.2), share="scope fork")
    m.box((15, 28.5, 11), (2, 2, 10), metal("scope axle", ramp="steel"))
    # the tube along x through the fork, tipped up 35 degrees about z: drawn level, turned about its own middle
    tip = (0, 0, 35)
    tube = lambda at, size, paint, share=None: m.box(at, size, paint, tip, share=share)
    tube((-6, 26.5, 13), (44, 6, 6), brass("tube", 4.4))
    tube((-6.02, 26.5, 13), (44, 6, 6), brass("tube", 4.4))
    for k, x in enumerate([2, 14, 26]):
        tube((x, 26, 12.5), (2, 7, 7), brass(("band", k), 5.4), share="scope band")
    tube((36, 25.5, 12), (6, 8, 8), brass("dew cap", 3.4))
    tube((41.6, 26.5, 13), (1, 6, 6), lens)
    tube((-10, 27.5, 14), (4, 4, 4), brass("eyepiece", 3.0))
    tube((-12, 28, 14.5), (2, 3, 3), lambda face, x, y, w, h: pc.R("coal lump", 1.2))
    tube((-2, 24, 15), (3, 2, 3), metal("focus knob", ramp="steel"))
    # the finder along its top
    tube((8, 33.5, 15), (14, 2, 2), brass("finder", 5.0))
    for k, x in enumerate([10, 18]):
        tube((x, 32.4, 15.5), (1, 1, 1), brass(("finder foot", k)), share="finder foot")
    return m.write("bronze", "a brass refractor tipped at the sky in a fork on a wooden tripod, a dew cap and glass at its far end, the eyepiece at its near one")


def nickel_iron_battery():
    """Edison's cells: eight nickel-plated steel cans in a crate of two rows, each with its filler cap and two posts, nickel straps cell to
    cell; the main terminals two bronze lugs at one end, a cable gland, a hatch with the maker's plate on the crate's front."""
    m = Parts("nickel-iron battery", w=256)

    def can(face, x, y, w, h):
        """A can's nickel: bright, ribbed every four pixels down its sides."""
        if face == "top":
            return tone("tin", 5.6 if min(x, w - 1 - x, y, h - 1 - y) == 0 else 4.8)
        return tone("tin", 5.2 if y == 0 else 3.4 if x % 4 == 0 else 4.4)
    m.box((1, 0, 1), (30, 3, 30), wood("nife tray", 6))
    for k, (at, size) in enumerate([((1, 3, 0.5), (30, 9, 1)), ((1, 3, 29.5), (30, 9, 1)), ((0.5, 3, 1.5), (1, 9, 28)), ((30.5, 3, 1.5), (1, 9, 28))]):
        m.box(at, size, wood(("nife crate", k)))
    for row, z in enumerate([3.5, 16.5]):
        for k, x in enumerate([2.5, 9.5, 16.5, 23.5]):
            m.box((x, 2.9, z), (6, 17, 12), can, share="nife can")
            m.box((x + 2, 19.8, z + 5), (2, 2, 2), metal("nife cap", ramp="steel"), share="nife cap")
            m.box((x + 1, 19.8, z + 1), (2, 2, 2), glow("ember", 3.6), share="nife post plus")
            m.box((x + 3.5, 19.8, z + 9.5), (2, 2, 2), metal("nife post", ramp="steel"), share="nife post minus")
    for row, z in enumerate([4.2, 26.2]):
        m.box((3, 22.2, z), (25, 1, 1), metal("nife strap", ramp="tin"), share="nife strap")
    m.box((28.4, 22.2, 4.5), (1, 1, 22), metal("nife strap across", ramp="tin"))
    # the main terminals: two bronze lugs out of the crate's -x end
    for k, z in enumerate([8, 20]):
        m.box((-0.6, 7, z), (1, 3, 3), metal("nife lug", ramp="bronze"), share="nife lug")
    m.box((9, 4, 0.2), (14, 7, 1), hatch)
    m.box((12, 6, -0.4), (8, 3, 1), metal("nife plate", ramp="bronze"))
    gland(m, 24, 5, 0.2, "nife gland")
    return m.write("tin", "eight nickel-plated cans of Edison's cells in a wooden crate, strapped in two rows, bronze terminals at one end")


def meteorite_textures():
    """Meteoric iron's painting is the iron-nickel's (its Widmanstatten bands are a meteorite's own); taenite's the same a tone up its
    ramp, the nickel-rich metal brighter; cast nickel's is tin's. All stay in data/palette.toml's colours."""
    from PIL import Image
    tex = DATA / "textures"
    ramp = [(0x54, 0x53, 0x56), (0x70, 0x6c, 0x69), (0x8c, 0x85, 0x7a), (0xa3, 0x9b, 0x8b)]
    up = {c: ramp[min(k + 1, len(ramp) - 1)] for k, c in enumerate(ramp)}
    src = Image.open(tex / "iron-nickel.png").convert("RGBA")
    src.save(tex / "meteoric iron.png")
    bright = Image.new("RGBA", src.size)
    bright.putdata([up.get(px[:3], px[:3]) + (px[3],) for px in src.getdata()])
    bright.save(tex / "taenite.png")
    # cast nickel: tin's silver-white block as it is
    Image.open(tex / "tin.png").save(tex / "nickel.png")
    return ["data/textures/meteoric iron.png", "data/textures/taenite.png", "data/textures/nickel.png"]


def nickel_ingot():
    """Nickel's ingot: the cast bar every metal has (`paint_clutter.ingot`), in tin's silver-white."""
    return pc.ingot("nickel", "tin", "iron-nickel")


MAKERS = [star_telescope, nickel_iron_battery, meteorite_textures, nickel_ingot]

if __name__ == "__main__":
    if sys.argv[1:] != ["check"]:
        files = sum((f() for f in MAKERS), [])
        drafts = DATA / "drafts.txt"
        have = drafts.read_text(encoding="utf-8").splitlines()
        drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
        print(f"{len(files)} files")
    names = [p.stem for p in (DATA / "models").glob("*.toml") if "tools/paint_sky.py" in p.read_text(encoding="utf-8").split("\n", 2)[1]]
    bad = check(names)
    print(f"{len(names)} models: " + ("\n".join(bad) or "check ok"))
    sys.exit(1 if bad else 0)
