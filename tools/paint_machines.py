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
    """A squared oak axle a metre long along x, its corners taken off (two boxes, one turned 45 degrees), with an
    iron band at each end where it meets the next."""
    m = Parts("wooden shaft", turn=[0, -90, 0])
    m.part("shaft", [4, 4, 4])
    m.box((0, 14, 14), (32, 4, 4), pc.wood("shaft"))
    m.box((0, 14, 14), (32, 4, 4), pc.wood("shaft corners"), (45, 0, 0))
    for k, x in enumerate([1, 29]):
        m.box((x, 13.5, 13.5), (2, 5, 5), pc.metal(("band", k), ramp="wrought iron"))
    # joined: a bolted coupling flange at that end, turning with the shaft
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("shaft coupling", side))
    return m.write("log", "a squared oak axle with an iron band at each end", more=TURNING % (("shaft",) * 5))


def coupling(m, x, key):
    """A square iron flange 1 px thick at `x` on the axle (y 16, z 16), wider than the iron band (painted boxes cost a
    quad a pixel, and every model shares `MAX_MQUADS`)."""
    m.box((x, 13.5, 13.5), (1, 5, 5), pc.metal(key, ramp="wrought iron"))


def crusher():
    """A stamp crusher: a stone bed in a frame of four oak posts under a beam, two oak stamps shod with copper that
    rise and drop, and the cam axle along x behind them that lifts them, turning."""
    m = Parts("crusher", w=256)
    m.box((3, 1, 4), (26, 5, 24), pc.stone("bed"))
    m.box((7, 6, 10), (18, 1, 12), pc.stone("bed top", "pebble"))
    for k, (x, z) in enumerate([(1, 3), (27, 3), (1, 25), (27, 25)]):
        m.box((x, 0, z), (4, 28, 4), pc.wood(("post", k)))
    for k, z in enumerate([3, 25]):
        m.box((1, 28, z), (30, 4, 4), pc.wood(("beam", k)))
    m.box((5, 24, 13), (22, 2, 6), pc.wood("guide"))
    # joined: where a shaft drives it, at the shaft's height (y 16, the cell's middle), a bearing block on the frame
    for side, x in [("-x", 0), ("+x", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((x, 13, 13), (2, 6, 6), pc.wood(("x bearing", side)))
    for side, z in [("-z", 0), ("+z", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((13, 13, z), (6, 6, 2), pc.wood(("z bearing", side)))
    m.part("stamps", [4, 4, 4])
    for k, x in enumerate([9, 18]):
        m.box((x, 10, 14), (4, 20, 4), pc.wood(("stamp", k)))
        m.box((x - 0.5, 7, 13.5), (5, 4, 5), pc.metal(("shoe", k)))
        m.box((x, 22, 18), (4, 2, 3), pc.wood(("tappet", k)))
    m.part("cams", [4, 2.75, 2.75])
    m.box((0, 20.5, 20.5), (32, 3, 3), pc.wood("cam axle"))
    for k, x in enumerate([9, 18]):
        m.box((x, 19, 19), (4, 6, 6), pc.wood(("cam", k)), (45 * k, 0, 0))
    more = """
# working: the cams turn and the stamps rise slowly and drop
[[clip]]
name = "work"
length = 1.0
loop = true
key = [
  { part = "cams", t = 0.0, turn = [0, 0, 0] },
  { part = "cams", t = 1.0, turn = [360, 0, 0] },
  { part = "stamps", t = 0.0, move = [0, 0, 0] },
  { part = "stamps", t = 0.7, move = [0, 1, 0], ease = "smooth" },
  { part = "stamps", t = 0.8, move = [0, 0, 0] },
  { part = "stamps", t = 1.0, move = [0, 0, 0] },
]

[[state]]
name = "working"
clip = "work"
"""
    return m.write("log", "a stone bed in an oak frame, two copper-shod stamps and the cam axle", more=more)


if __name__ == "__main__":
    files = water_wheel() + wooden_shaft() + crusher()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
