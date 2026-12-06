#!/usr/bin/env python3
"""The first machines' models (ADR 0374): the water wheel, the wooden shaft and the crusher,
painted boxes at 32 px a metre in tools/paint_clutter.py's style, each with a part that moves in its `working` state
(the server tells clients which shafts turn). Every file goes on data/drafts.txt.

    python -I tools/paint_machines.py

The boxes of an axle (the wheel, the shaft) are laid along x, and its body turned a quarter about y onto the model's
z: a block's turn points the model's +z along `edit::TURNS` (client `models::turned`), the way its axle joins
(`shaft::axis`). Pre-turn +x is then the model's +z.

Connected looks: a part named `link+x`, `link-x`, `link+z` or `link-z` (the side of the model as drawn at turn 0;
under it, its children too) is drawn only while the neighbour on that side is joined to this block
(`engine::links::linked`): a shaft's coupling where it meets the next, the crusher's bearing where a shaft drives it.
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402  the painter, its ramps and paints

OUT, DATA = pc.OUT, pc.DATA


class Parts(pc.Model):
    """A model of named parts in one painting: boxes go to the part named last (`part`); each part after the first
    hangs from the first and turns about `pivot` (voxels, 8 a metre)."""

    def __init__(self, name, w=128, turn=None):
        super().__init__(name, w)
        # (name, pivot, parent, rest turn); an axle's body turned about the cell's middle
        self.parts = [("body", [4, 4, 4] if turn else [0, 0, 0], "", turn)]
        self.of = []

    def part(self, name, pivot, parent="body"):
        self.parts.append((name, pivot, parent, None))

    def box(self, at, size, paint, turn=(0, 0, 0), share=None):
        n = len(self.boxes)
        super().box(at, size, paint, turn, share)
        self.of += [self.parts[-1][0]] * (len(self.boxes) - n)

    def write(self, colours, note, item=None, more=""):
        files = super().write(colours, note, item)
        path = OUT / f"{self.name}.toml"
        head = path.read_text(encoding="utf-8").split("\n[[part]]")[0].replace("clutter, ADR 0082", "a block's model, ADR 0374")
        head = head.replace("made by tools/paint_clutter.py", "made by tools/paint_machines.py")
        lines = [head.rstrip("\n")]
        for name, pivot, parent, turn in self.parts:
            lines += ["", "[[part]]", f'name = "{name}"']
            if parent:
                lines += [f'parent = "{parent}"', "at = [0, 0, 0]"]
            if any(pivot):
                lines.append(f"pivot = [{', '.join(str(float(v)) for v in pivot)}]")
            lines += ["box = [1, 1, 1]", 'voxels = "."']
            if turn:
                lines.append(f"turn = [{', '.join(str(float(t)) for t in turn)}]")
            for (at, size, turn, uv), of in zip(self.boxes, self.of):
                if of != name:
                    continue
                lines += ["", "[[part.boxes]]", f"at = [{', '.join(str(round(float(a), 3)) for a in at)}]", f"size = [{', '.join(map(str, size))}]"]
                if any(turn):
                    lines.append(f"turn = [{', '.join(str(round(float(t), 3)) for t in turn)}]")
                lines.append(f"uv = [{uv[0]}, {uv[1]}]")
        path.write_text("\n".join(lines) + "\n" + more, encoding="utf-8")
        return files


def about_x(m, size, r, a, paint, x, radial=True, share=None):
    """A box whose middle lies `r` px from the axle (y 16, z 16) at angle `a` (degrees from +z towards +y), its z
    edge laid radial (or tangent), its x edge along the axle from `x`."""
    sx, sy, sz = size
    rad = math.radians(a)
    cy, cz = 16 + r * math.sin(rad), 16 + r * math.cos(rad)
    m.box((x, cy - sy / 2, cz - sz / 2), size, paint, (-a if radial else 90 - a, 0, 0), share)


TURNING = """
# working: it turns while its shaft does (the server's `ToClient::Turning`)
[[clip]]
name = "turn"
length = 4.0
loop = true
key = [
  { part = "%s", t = 0.0, turn = [0, 0, 0] },
  { part = "%s", t = 1.0, turn = [90, 0, 0] },
  { part = "%s", t = 2.0, turn = [180, 0, 0] },
  { part = "%s", t = 3.0, turn = [270, 0, 0] },
  { part = "%s", t = 4.0, turn = [360, 0, 0] },
]

[[state]]
name = "working"
clip = "turn"
"""


def water_wheel():
    """An undershot wheel 2 m across on an axle along x: two rims of eight felloes, four spokes to each, eight
    paddles between the rims, and an iron-banded hub; a bearing block at each end of the axle stands still."""
    m = Parts("water wheel", w=256, turn=[0, -90, 0])
    for k, x in enumerate([0, 29]):
        m.box((x, 12, 12), (3, 8, 8), pc.wood(("bearing", k)))
    m.part("wheel", [4, 4, 4])
    m.box((0, 14.5, 14.5), (32, 3, 3), pc.wood("axle"))
    m.box((12, 12, 12), (8, 8, 8), pc.metal("hub", ramp="wrought iron"))
    for side, x in enumerate([3, 27]):
        for k in range(8):
            about_x(m, (2, 3, 25), 31, 45 * k + 22.5, pc.wood(("felloe", side, k)), x, radial=False, share="felloe")
        for k in range(4):
            about_x(m, (2, 2, 26), 15, 90 * k, pc.wood(("spoke", side, k)), x, share="spoke")
    for k in range(8):
        about_x(m, (26, 2, 12), 27, 45 * k + 22.5, pc.wood(("paddle", k), 4), 3, share="paddle")
    # joined: an iron coupling flange on the axle's end, outside the bearing, turning with it
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="wheel")
        coupling(m, x, ("wheel coupling", side))
    return m.write("log", "an undershot wheel of oak, two rims, spokes and eight paddles", more=TURNING % (("wheel",) * 5))


def wooden_shaft():
    """An octagonal oak axle along x (two boxes, one turned 45 degrees, so its corners are taken off), an iron key
    laid along its top, an iron collar with its bolts at each end where it meets the next, and a bolted coupling
    flange at either end."""
    m = Parts("wooden shaft", turn=[0, -90, 0])
    m.part("shaft", [4, 4, 4])
    m.box((0, 13, 13), (32, 6, 6), pc.wood("shaft"))
    m.box((0, 13, 13), (32, 6, 6), pc.wood("shaft corners"), (45, 0, 0))
    # the key: a slim iron bar in the axle's top, its ends under the collars
    m.box((4, 19, 15), (24, 1, 2), pc.metal("key", ramp="wrought iron"))
    for k, x in enumerate([0, 29]):
        m.box((x, 12, 12), (3, 8, 8), pc.metal(("collar", k), ramp="wrought iron"))
    # joined: a bolted coupling flange at that end, turning with the shaft
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("shaft coupling", side))
    return m.write("log", "an octagonal oak axle with a key, iron collars and a coupling", more=TURNING % (("shaft",) * 5))


def coupling(m, x, key):
    """A square iron flange 1 px thick at `x` on the axle (y 16, z 16), wider than the iron band (painted boxes cost a
    quad a pixel, and every model shares `MAX_MQUADS`)."""
    m.box((x, 13.5, 13.5), (1, 5, 5), pc.metal(key, ramp="wrought iron"))


def crusher():
    """A stamp crusher, a hand taller than its cell so its works show: a stone bed under an open oak frame, two
    copper-shod oak stamps rising and dropping on the cam axle above them half a cycle apart, the axle's flywheel at
    one end, and a hopper feeding the bed."""
    m = Parts("crusher", w=256)
    m.box((3, 1, 4), (26, 6, 24), pc.stone("bed"))
    m.box((7, 7, 9), (18, 1, 14), pc.stone("bed top", "pebble"))
    # the frame: four corner posts and two top beams, open front and back so the stamps show
    for k, (x, z) in enumerate([(1, 2), (28, 2), (1, 26), (28, 26)]):
        m.box((x, 0, z), (3, 36, 3), pc.wood(("post", k)))
    for k, x in enumerate([1, 28]):
        m.box((x, 36, 2), (3, 3, 27), pc.wood(("beam", k)))
    for k, z in enumerate([6, 23]):
        m.box((2, 32, z), (28, 3, 3), pc.wood(("cross beam", k)))
    # the hopper behind the stamps: oak walls about an open mouth, and a chute down into the bed
    for k, (x, z, sx, sz) in enumerate([(6, 12, 20, 2), (6, 20, 20, 2), (6, 14, 2, 6), (24, 14, 2, 6)]):
        m.box((x, 20, z), (sx, 10, sz), pc.wood(("hopper", k)))
    m.box((11, 16, 13), (10, 4, 6), pc.wood("chute"))
    # joined: where a shaft drives it, at the shaft's height (y 16, the cell's middle), a bearing block on the frame
    for side, x in [("-x", 0), ("+x", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((x, 13, 13), (2, 6, 6), pc.wood(("x bearing", side)))
    for side, z in [("-z", 0), ("+z", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((13, 13, z), (6, 6, 2), pc.wood(("z bearing", side)))
    # the two stamps: a beam with an iron band, its copper shoe, and the tappet a cam lifts
    for k, x in enumerate([9, 18]):
        m.part(f"stamp{k}", [4, 4, 4])
        m.box((x, 7, 15), (5, 26, 5), pc.wood(("stamp", k)))
        m.box((x, 13, 15), (5, 2, 5), pc.metal(("stamp band", k), ramp="wrought iron"))
        m.box((x - 1, 5, 14), (7, 4, 7), pc.metal(("shoe", k), ramp="copper nugget"))
        m.box((x, 31, 19), (5, 2, 5), pc.wood(("tappet", k)))
    # the cams above: the axle and two lobes, each a square turned 45 degrees set off its middle, with the flywheel
    # (it turns about the axle's line: y 36.5 px, z 21.5 px, in voxels at 8 a metre: 9.125 and 5.375)
    m.part("cams", [4, 9.125, 5.375])
    m.box((0, 35, 20), (32, 3, 3), pc.wood("cam axle"))
    for k, x in enumerate([9, 18]):
        m.box((x, 33, 18), (5, 7, 7), pc.metal(("cam", k), ramp="wrought iron"), (45, 0, 0))
        m.box((x, 30, 19), (5, 2, 5), pc.metal(("lobe", k), ramp="wrought iron"))
    m.box((29, 25, 25), (3, 20, 20), pc.wood("flywheel"))
    more = """
# working: the cams turn about the axle they are on, and the stamps rise on them and drop, their tappets under
# the lobes: the lobes are in line with one another, so the two stamps are lifted together (1.25 voxels is what a
# lobe of this size lifts a tappet)
[[clip]]
name = "work"
length = 1.0
loop = true
key = [
  { part = "cams", t = 0.0, turn = [0, 0, 0] },
  { part = "cams", t = 1.0, turn = [360, 0, 0] },
  { part = "stamp0", t = 0.0, move = [0, 1.25, 0] },
  { part = "stamp0", t = 0.09, move = [0, 0, 0] },
  { part = "stamp0", t = 0.9, move = [0, 0, 0] },
  { part = "stamp0", t = 1.0, move = [0, 1.25, 0], ease = "smooth" },
  { part = "stamp1", t = 0.0, move = [0, 1.25, 0] },
  { part = "stamp1", t = 0.09, move = [0, 0, 0] },
  { part = "stamp1", t = 0.9, move = [0, 0, 0] },
  { part = "stamp1", t = 1.0, move = [0, 1.25, 0], ease = "smooth" },
]

[[state]]
name = "working"
clip = "work"
"""
    return m.write("log", "a stone bed under an open oak frame, two copper-shod stamps and a cam axle with its flywheel", more=more)


if __name__ == "__main__":
    files = water_wheel() + wooden_shaft() + crusher()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
