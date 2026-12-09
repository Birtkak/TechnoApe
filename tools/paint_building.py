#!/usr/bin/env python3
"""Make the building and decorating models (ADR 0416): data/models/<name>.toml as painted boxes and <name>.png their
painting, at 32 pixels a metre, from data/palette.toml's colours (tools/paint_clutter.py's painter and paints).
Every file goes on data/drafts.txt.

    python -I tools/paint_building.py

A model stands in its cell with its corner at 0 (x and z 0..32 px, y up); its +z is the way its row's `turn` faces
(the look it was placed along). A part named `link+x`, `link-x`, `link+z` or `link-z` is drawn only while the
neighbour on that side is joined (a fence's rails, `engine::links`).
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402  the painter, its ramps and paints
from paint_machines import Parts  # noqa: E402  a model of named parts

SIDES = {"+x": (1, 0), "-x": (-1, 0), "+z": (0, 1), "-z": (0, -1)}


class Built(Parts):
    def write(self, colours, note):
        files = super().write(colours, note)
        path = pc.OUT / f"{self.name}.toml"
        text = path.read_text(encoding="utf-8").replace("ADR 0374", "ADR 0416").replace("tools/paint_machines.py", "tools/paint_building.py")
        path.write_text(text, encoding="utf-8")
        return files


def arm(m, side, y, high, thick, paint, lo):
    """A bar from `lo` px off the cell's middle out to its edge on `side`, `high` tall and `thick` across, its foot
    at `y`."""
    dx, dz = SIDES[side]
    reach = 16 - lo
    a = 16 + lo if dx + dz > 0 else 0
    if dx:
        m.box((a, y, 16 - thick / 2), (reach, high, thick), paint)
    else:
        m.box((16 - thick / 2, y, a), (thick, high, reach), paint)


def joined(m, each):
    """The four sides' parts, each drawn by `each(side)`."""
    for side in SIDES:
        m.part(f"link{side}", [4, 4, 4])
        each(side)


def wooden_fence():
    m = Built("wooden fence")
    m.box((13, 0, 13), (6, 30, 6), pc.wood("fence post"))
    m.box((12, 30, 12), (8, 2, 8), pc.wood("fence cap", 8))
    joined(m, lambda s: [arm(m, s, y, 4, 2, pc.wood(("fence rail", s, y)), 3) for y in (9, 20)])
    return m.write("log", "a plank fence: a capped post, two rails to each side joined")


def wattle_fence():
    m = Built("wattle fence")
    m.box((15, 0, 15), (2, 30, 2), pc.rock("twig", "wattle stake"))

    def side(s):
        dx, dz = SIDES[s]
        # a thinner stake half way, and four rods woven past it, now before it and now behind
        m.box((15 + 8 * dx, 0, 15 + 8 * dz), (2, 28, 2), pc.rock("twig", ("wattle stake", s)))
        for k, y in enumerate((4, 10, 16, 22)):
            arm(m, s, y, 3, 1, pc.rock("twig", ("wattle rod", s, k), 0.6 if k % 2 else 0.0), 1)
    joined(m, side)
    return m.write("log", "a wattle fence: a stake, rods woven to each side joined")


def palisade():
    m = Built("palisade", w=256)
    log = pc.rock("twig", "palisade log", -0.6)
    m.box((11, 0, 11), (10, 36, 10), log)
    m.box((13, 36, 13), (6, 4, 6), pc.wood("palisade point"))
    m.box((15, 40, 15), (2, 3, 2), pc.wood("palisade tip"))

    def side(s):
        dx, dz = SIDES[s]
        arm(m, s, 0, 33, 9, pc.rock("twig", ("palisade log", s), -0.6), 5)
        m.box((13.5 + 10 * dx, 33, 13.5 + 10 * dz), (5, 4, 5), pc.wood(("palisade point", s)))
        a = 21.5 if dx + dz > 0 else 0.5  # the lashing, short of the log's ends
        m.box((a, 22, 11) if dx else (11, 22, a), (10, 2, 10), pc.rock("cord", ("palisade lashing", s)))
    joined(m, side)
    return m.write("log", "a palisade: a sharpened log taller than a block, half logs lashed to each side joined")


def stone_wall():
    m = Built("stone wall", w=256)
    m.box((10, 0, 10), (12, 28, 12), pc.stone("wall pillar"))
    m.box((9, 28, 9), (14, 3, 14), pc.stone("wall pillar cap", moss=0.3))

    def side(s):
        arm(m, s, 0, 24, 9, pc.stone(("wall", s)), 6)
        arm(m, s, 24, 2, 11, pc.stone(("wall cap", s), moss=0.3), 6)
    joined(m, side)
    return m.write("stone", "a dry stone wall: a capped pillar, a lower wall to each side joined")


def railing(metal_name, ramp, look):
    m = Built(f"{metal_name} railing")
    m.box((15, 0, 15), (2, 31, 2), pc.metal(("railing post", metal_name), None, ramp))
    m.box((14.5, 31, 14.5), (3, 1, 3), pc.metal(("railing knob", metal_name), None, ramp))

    def side(s):
        dx, dz = SIDES[s]
        arm(m, s, 29, 2, 2, pc.metal(("handrail", metal_name, s), "y+", ramp), 1)
        arm(m, s, 15, 1, 1, pc.metal(("knee rail", metal_name, s), None, ramp), 1)
        m.box((15.6 + 8 * dx, 3, 15.6 + 8 * dz), (1, 26, 1), pc.metal(("baluster", metal_name, s), None, ramp))
        arm(m, s, 0, 3, 1, pc.metal(("kick plate", metal_name, s), None, ramp), 1)
    joined(m, side)
    return m.write(look, f"a {metal_name} railing for a walkway: a post, a handrail, a knee rail and a kick plate to each side joined")


def gate(name, stile, rail, picket, note):
    """A double gate across its cell's x, shut and swung open to +z: two leaves, each hung on its stile at the cell's
    edge."""
    written = []
    for swung in (False, True):
        m = Built(f"open {name}" if swung else name)
        for k, x in enumerate((0, 29)):
            m.box((x, 0, 14.5), (3, 29, 3), stile((name, "stile", k)))
            for j, y in enumerate((8, 21)):
                at, size = ((0.5, y, 17.5), (2, 3, 12)) if swung else ((3, y, 15), (13, 3, 2))
                m.box((at[0] if k == 0 else 32 - at[0] - size[0], at[1], at[2]), size, rail((name, "rail", k, j)))
            for j, d in enumerate((4, 9)):
                at, size = ((1, 5, 17.5 + d), (1, 22, 2)) if swung else ((3 + d, 5, 15.5), (2, 22, 1))
                m.box((at[0] if k == 0 else 32 - at[0] - size[0], at[1], at[2]), size, picket((name, "picket", k, j)))
        written += m.write("log", note + (", swung open" if swung else ""))
    return written


def hatch(name, panel, band, colours, note):
    """A cell's lid at its top, hinged at +z, a ring to pull it by; open, it hangs down the +z side, rungs on it."""
    written = []
    m = Built(name)
    m.box((0, 28, 0), (32, 4, 32), panel((name, "lid")))
    for k, x in enumerate((5, 25)):
        m.box((x, 27.5, 0.5), (2, 5, 31), band((name, "band", k)))
    m.box((14, 32, 4), (4, 1, 4), band((name, "ring")))
    written += m.write(colours, note)
    m = Built(f"open {name}")
    m.box((0, 0, 28), (32, 32, 4), panel((name, "lid")))
    for k, x in enumerate((5, 25)):
        m.box((x, 0.5, 27.5), (2, 31, 5), band((name, "band", k)))
    for k, y in enumerate((4, 11.5, 19, 26.5)):
        m.box((7, y, 26), (18, 2, 2), band((name, "rung", k)))
    written += m.write(colours, note + ", open: hanging down its hinge side, rungs to climb")
    return written


def iron_ladder():
    m = Built("iron ladder")
    iron = lambda seed: pc.metal(seed, None, "wrought iron")  # noqa: E731
    for k, x in enumerate((5, 25)):
        m.box((x, 0, 29), (2, 32, 2), iron(("iron ladder rail", k)))
    for k, y in enumerate((3, 9.5, 16, 22.5, 29)):
        m.box((7, y, 29.5), (18, 2, 1), iron(("iron ladder rung", k)))
    for k, y in enumerate((8, 24)):  # the stand-offs that hold it off the wall
        for j, x in enumerate((5, 25)):
            m.box((x, y, 31), (2, 1, 1), iron(("iron ladder foot", k, j)))
    return m.write("hematite", "an iron ladder against the wall")


def make():
    wood, twig = pc.wood, lambda seed: pc.rock("twig", seed)  # noqa: E731
    iron = lambda seed: pc.metal(seed, None, "wrought iron")  # noqa: E731
    written = wooden_fence() + wattle_fence() + palisade() + stone_wall()
    written += railing("copper", "copper nugget", "copper") + railing("iron", "wrought iron", "hematite")
    written += gate("wooden gate", wood, wood, wood, "a double plank gate hung between two stiles")
    written += gate("wattle gate", twig, twig, lambda seed: pc.rock("cord", seed), "a double gate of sticks, bound with cord")
    written += hatch("wooden trapdoor", lambda seed: wood(seed, 8), lambda seed: pc.metal(seed, None, "wrought iron"), "log", "a plank trapdoor, iron bands and a ring")
    written += hatch("iron hatch", iron, lambda seed: pc.metal(seed, "y+", "steel"), "hematite", "an iron hatch, steel ribs and a ring")
    return written + iron_ladder()


if __name__ == "__main__":
    files = make()
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
