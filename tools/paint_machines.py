#!/usr/bin/env python3
"""The first machines' models (ADR 0374): the water wheel, the wooden shaft, the crusher and the
portable boiler (ADR 0384),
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
    # (half a pixel short of either end, and the collars a pixel in: two boxes' ends on one plane flicker)
    m.box((0.5, 13, 13), (31, 6, 6), pc.wood("shaft corners"), (45, 0, 0))
    # the key: a slim iron bar in the axle's top, its ends under the collars
    m.box((4, 19, 15), (24, 1, 2), pc.metal("key", ramp="wrought iron"))
    for k, x in enumerate([1, 28]):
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
    """A stamp crusher inside its one cell (a chute stands on it, ADR 0374): a stone bed under an open oak frame, two
    copper-shod oak stamps that the cams beside them lift and let fall half a turn apart, the cam axle's flywheel
    outside the frame at one end, and a narrow hopper down the back into the bed."""
    m = Parts("crusher", w=256)
    m.box((3, 1, 4), (23, 5, 25), pc.stone("bed"))
    m.box((5, 6, 7), (19, 1, 16), pc.stone("bed top", "pebble"))
    # the frame: four corner posts, a beam along each side on top, a rail under each end of the axle, one beam across
    # the front; open front and sides so the works show
    for k, (x, z) in enumerate([(2, 2), (24, 2), (2, 27), (24, 27)]):
        m.box((x, 0, z), (3, 28, 3), pc.wood(("post", k)))
    for k, x in enumerate([2, 24]):
        m.box((x, 28, 2), (3, 3, 28), pc.wood(("beam", k)))
        m.box((x, 17, 5), (3, 3, 22), pc.wood(("axle rail", k)))
    m.box((5, 28, 3), (19, 3, 3), pc.wood("cross beam"))
    # the hopper between the back posts: oak walls about an open mouth, and a chute down into the bed
    for k, (x, z, sx, sz) in enumerate([(6, 24, 17, 1), (6, 29, 17, 1), (6, 25, 1, 4), (22, 25, 1, 4)]):
        m.box((x, 20, z), (sx, 10, sz), pc.wood(("hopper", k)))
    m.box((10, 6, 24.5), (9, 14, 4), pc.wood("chute"))
    # joined: where a shaft drives it, at the shaft's height (y 16, the cell's middle), a bearing block on the frame
    for side, x in [("-x", 0), ("+x", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((x, 13, 13), (2, 6, 6), pc.wood(("x bearing", side)))
    for side, z in [("-z", 0), ("+z", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((13, 13, z), (6, 6, 2), pc.wood(("z bearing", side)))
    # the two stamps in front of the axle: a beam with an iron band, its copper shoe on the bed, and the tappet that
    # reaches over the cam beside it
    for k, (x, tappet) in enumerate([(6, 7), (19, 15)]):
        m.part(f"stamp{k}", [4, 4, 4])
        m.box((x, 9, 10), (4, 18, 4), pc.wood(("stamp", k)))
        m.box((x - 0.5, 13, 9.5), (5, 2, 5), pc.metal(("stamp band", k), ramp="wrought iron"))
        m.box((x - 1, 7, 9), (6, 4, 6), pc.metal(("shoe", k), ramp="copper nugget"))
        m.box((tappet, 25.5, 9.5), (7, 2, 9), pc.wood(("tappet", k)))
    # the cams: the axle (its line y 21.5, z 16 px: in voxels, 4 px each, 5.375 and 4), on it a hub and a lobe for each
    # stamp, one down while the other is up, and the flywheel, two squares an eighth of a turn apart, about the same line
    m.part("cams", [4, 5.375, 4])
    m.box((1, 20, 14.5), (30, 3, 3), pc.wood("cam axle"))
    for k, (x, y) in enumerate([(11, 14.5), (15, 21.5)]):
        m.box((x, 19, 13.5), (3, 5, 5), pc.metal(("cam", k), ramp="wrought iron"), (45, 0, 0))
        m.box((x + 0.5, y, 15), (2, 7, 2), pc.metal(("lobe", k), ramp="wrought iron"))
    m.box((28, 14.5, 9), (2, 14, 14), pc.wood("flywheel"))
    m.box((28.5, 14.5, 9), (1, 14, 14), pc.wood("flywheel corners"), (45, 0, 0))
    # a lobe 7 px long meets its tappet (4 px over the axle) 63 degrees before it is upright, lifts it 3 px, slips off
    # its end 29 degrees past and the stamp falls: (degrees from upright, px)
    lift = [(-63, 0), (-45, 1.7), (-25, 2.8), (0, 3.05), (29, 2.65), (47, 0)]
    keys = []
    for k, rest in enumerate([180, 0]):
        at = sorted((((rest + a) / 360) % 1, px / 4) for a, px in lift)
        # (the loop's ends: the lobe that is upright there holds its stamp up)
        ends = 3.05 / 4 if rest == 0 else 0
        at = [(0.0, ends)] + [a for a in at if a[0] > 0] + [(1.0, ends)]
        keys += [f'  {{ part = "stamp{k}", t = {t:.4f}, move = [0, {v:.4f}, 0] }},' for t, v in at]
    more = """
# working: the cams turn about their axle, each lobe lifts its stamp by the tappet and lets it fall, half a turn apart
[[clip]]
name = "work"
length = 1.0
loop = true
key = [
  { part = "cams", t = 0.0, turn = [0, 0, 0] },
  { part = "cams", t = 1.0, turn = [360, 0, 0] },
""" + "\n".join(keys) + """
]

[[state]]
name = "working"
clip = "work"
"""
    return m.write("log", "a stone bed under an open oak frame, two copper-shod stamps and a cam axle with its flywheel", more=more)


def portable_boiler():
    """A portable boiler a block and a half tall (ADR 0384), the wooden shaft running right through it along x: a stone
    firebox under it, behind the shaft an upright eight-sided bronze boiler with its chimney, and in front a cylinder
    whose rod pushes a yoke to and fro round the eccentric on the shaft, with a flywheel beside it."""
    m = Parts("portable boiler", w=256, turn=[0, -90, 0])
    bronze = lambda key: pc.metal(key, ramp="bronze")
    iron = lambda key: pc.metal(key, ramp="wrought iron")
    # the bed, and the firebox's door in its front
    m.box((1, 0, 1), (30, 8, 30), pc.stone("firebox"))
    m.box((3, 0.5, 0.5), (11, 7, 1), iron("door frame"))
    m.box((5, 1.5, 0), (7, 5, 1), pc.glow("door"))
    # the boiler: eight sides of two crossed boxes (middle x 9, z 25.5), two iron bands, a dome and the chimney
    m.box((3, 8, 21.5), (12, 28, 8), bronze("boiler"))
    m.box((5, 7.5, 19.5), (8, 29, 12), bronze("boiler sides"))
    for k, y in enumerate([11, 31]):
        m.box((2.5, y, 21), (13, 2, 9), iron(("band", k)))
        m.box((4.5, y + 0.25, 19), (9, 2, 13), iron(("band sides", k)))
    m.box((5.5, 36, 22), (7, 3, 7), bronze("dome"))
    m.box((7, 38.5, 23.5), (4, 8, 4), iron("chimney"))
    m.box((6, 45, 22.5), (6, 3, 6), iron("chimney cap"))
    # the steam pipe: out of the boiler's side, forward over the shaft and down into the cylinder
    m.box((14.5, 27, 24), (6, 2, 2), bronze("outlet"))
    m.box((19, 26.5, 4), (2, 2, 21), bronze("pipe"))
    m.box((19.25, 18, 3.5), (2, 9, 2), bronze("drop"))
    # the cylinder on its saddle, flanged at both ends, level with the shaft
    m.box((17.5, 7.5, 2), (5, 6, 5), iron("saddle"))
    m.box((17, 13, 1), (6, 6, 7), bronze("cylinder"))
    for k, z in enumerate([0.25, 7.5]):
        m.box((16.5, 12.5, z), (7, 7, 1), iron(("flange", k)))
    # the shaft's two bearings, on the bed
    for k, x in enumerate([3.5, 28]):
        m.box((x, 7.75, 12.5), (2, 6, 7), iron(("bearing", k)))
        m.box((x - 0.25, 11.5, 11.5), (2, 9, 9), pc.wood(("bearing block", k)))
    # the rod and its yoke, drawn at the stroke's middle, round the eccentric (radius 3.5, its middle 2.5 off the shaft's)
    m.part("rod", [4, 4, 4])
    m.box((19.25, 15.25, 7.75), (1, 1, 4), iron("rod"))
    for k, z in enumerate([11, 20]):
        m.box((19, 9, z), (2, 14, 1), iron(("cheek", k)))
    for k, y in enumerate([8.5, 22.5]):
        m.box((19.25, y, 11.25), (1, 1, 9), iron(("yoke end", k)))
    # the shaft itself, as `wooden_shaft` draws it, so a run of shafts goes on through
    m.part("shaft", [4, 4, 4])
    m.box((0, 13, 13), (32, 6, 6), pc.wood("boiler shaft"))
    m.box((0.5, 13, 13), (31, 6, 6), pc.wood("boiler shaft corners"), (45, 0, 0))
    m.box((7, 19, 15), (20, 1, 2), iron("key"))
    for k, x in enumerate([1, 30]):
        m.box((x, 12, 12), (1, 8, 8), iron(("collar", k)))
    m.box((19.5, 14, 11.5), (1, 9, 9), iron("eccentric"))
    m.box((19.25, 14, 11.5), (1, 9, 9), iron("eccentric corners"), (45, 0, 0))
    # (the flywheel: a hub, four spokes and eight felloes)
    m.box((24.5, 11.5, 11.5), (3, 9, 9), iron("hub"))
    for k in range(4):
        about_x(m, (1, 2, 6), 6, 90 * k, iron(("spoke", k)), 25.5, share="boiler spoke")
    for k in range(8):
        about_x(m, (2, 2, 8), 9, 45 * k + 22.5, iron(("felloe", k)), 25, radial=False, share="boiler felloe")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("boiler coupling", side))
    # the eccentric's middle 2.5 px over the shaft's at rest: turned by a about x (+y towards +z) it lies 2.5 sin a along
    # z, and the yoke with it
    n = 16
    keys = [f'  {{ part = "rod", t = {4 * k / n:.4f}, move = [0, 0, {2.5 / 4 * math.sin(2 * math.pi * k / n):.4f}] }},' for k in range(n + 1)]
    more = """
# the fire door, over the chimney, and the cylinder's end
[[point]]
name = "door"
part = "body"
at = [2.125, 1, -0.25]

[[point]]
name = "chimney"
part = "body"
at = [2.25, 12.25, 6.375]

[[point]]
name = "steam"
part = "body"
at = [5, 5, 0.25]

# the shaft turns as the ones joined to it (`TURNING`'s 4 s) and the rod goes to and fro with its eccentric
[[clip]]
name = "turn"
length = 4.0
loop = true
key = [
  { part = "shaft", t = 0.0, turn = [0, 0, 0] },
  { part = "shaft", t = 4.0, turn = [360, 0, 0] },
""" + "\n".join(keys) + """
]

# lit: its fire burns and the water is not boiling yet; turning: its shaft turns, its fire out; working: both
[[state]]
name = "lit"
effects = [{ effect = "smoke", point = "chimney" }]
sound = "furnace.burn"
light = { point = "door", colour = "lamp", strength = 0.8 }

[[state]]
name = "turning"
clip = "turn"

[[state]]
name = "working"
clip = "turn"
effects = [{ effect = "smoke", point = "chimney" }, { effect = "steam", point = "steam" }]
sound = "furnace.burn"
light = { point = "door", colour = "lamp", strength = 0.8 }
"""
    return m.write("copper", "a stone firebox, an upright bronze boiler with its chimney, and a cylinder turning the oak shaft through it", more=more)


if __name__ == "__main__":
    files = water_wheel() + wooden_shaft() + crusher() + portable_boiler()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
