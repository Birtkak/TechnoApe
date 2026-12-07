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
    """A portable boiler inside its one cell (ADR 0384): a stone firebox with an iron door, an eight-sided bronze drum on
    its back half with a chimney, and in front of it a cylinder whose rod pushes a slotted yoke to and fro, which turns
    the crank on the axle through the cell's middle (where a shaft joins); the flywheel outside at one end."""
    m = Parts("portable boiler", w=256)
    bronze = lambda key: pc.metal(key, ramp="bronze")
    iron = lambda key: pc.metal(key, ramp="wrought iron")
    m.box((2, 0, 3), (23, 10, 27), pc.stone("firebox"))
    m.box((7, 1, 2), (12, 8, 1), iron("door frame"))
    m.box((9, 2, 1.5), (8, 6, 1), pc.glow("door"))
    # the drum along x, its middle y 17, z 26, two iron bands round it; the chimney at one end
    m.box((3, 11, 22), (20, 12, 8), bronze("drum"))
    m.box((3.5, 13, 20.5), (19, 8, 11), bronze("drum sides"))
    for k, x in enumerate([6, 18]):
        m.box((x, 10.5, 21.5), (2, 13, 9), iron(("band", k)))
    m.box((3.5, 22, 24), (4, 10, 4), iron("chimney"))
    # the steam pipe: up out of the drum, forward and down into the cylinder
    m.box((12, 23, 25), (2, 4, 2), bronze("riser"))
    m.box((12, 25, 4), (2, 2, 21), bronze("pipe"))
    m.box((12, 19, 4), (2, 6, 2), bronze("drop"))
    # the cylinder, flanged at both ends, on its saddle
    m.box((10, 10, 3), (6, 3, 5), iron("saddle"))
    m.box((10, 13, 2), (6, 6, 8), bronze("cylinder"))
    for k, z in enumerate([1.5, 9]):
        m.box((9.5, 12.5, z), (7, 7, 1), iron(("flange", k)))
    for k, x in enumerate([4, 20]):
        m.box((x, 10, 14), (3, 5, 4), iron(("axle stand", k)))
    # joined: the bearing where a shaft is driven, as the crusher's
    for side, x in [("-x", 0), ("+x", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((x, 13, 13), (2, 6, 6), iron(("x bearing", side)))
    for side, z in [("-z", 0), ("+z", 30)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((13, 13, z), (6, 6, 2), iron(("z bearing", side)))
    # the rod and its yoke, drawn at the stroke's middle: two cheeks with the slot the crank's pin rides in between
    m.part("rod", [4, 4, 4])
    m.box((12.5, 15.5, 6), (1, 1, 8), iron("rod"))
    for k, z in enumerate([14, 17]):
        m.box((12, 11.5, z), (2, 9, 1), iron(("cheek", k)))
    for k, y in enumerate([11, 20]):
        m.box((12, y, 14), (2, 1, 4), iron(("yoke end", k)))
    m.part("crank", [4, 4, 4])
    m.box((2, 15, 15), (10, 2, 2), iron("axle"))
    m.box((15, 15, 15), (14, 2, 2), iron("axle 2"))
    for k, x in enumerate([11, 14]):
        m.box((x, 14.5, 14.5), (1, 6, 3), iron(("web", k)))
    m.box((12, 18, 15), (2, 2, 2), iron("pin"))
    # (the flywheel: a hub, four spokes and eight felloes, at x 26)
    for k in range(4):
        about_x(m, (1, 2, 10), 5, 90 * k, iron(("spoke", k)), 26.5, share="boiler spoke")
    for k in range(8):
        about_x(m, (2, 2, 9), 10.5, 45 * k + 22.5, iron(("felloe", k)), 26, radial=False, share="boiler felloe")
    # the pin 3 px over the axle at rest: turned by a about x (+y towards +z) it lies 3 sin a along z, and the rod with it
    n = 16
    keys = [f'  {{ part = "rod", t = {2 * k / n:.4f}, move = [0, 0, {3 / 4 * math.sin(2 * math.pi * k / n):.4f}] }},' for k in range(n + 1)]
    more = """
# the fire door, over the chimney, and the cylinder's end
[[point]]
name = "door"
part = "body"
at = [3.25, 1.25, 0.25]

[[point]]
name = "chimney"
part = "body"
at = [1.375, 8, 6.5]

[[point]]
name = "steam"
part = "body"
at = [3.25, 5, 0.5]

# the crank turns and the rod goes to and fro with its pin
[[clip]]
name = "turn"
length = 2.0
loop = true
key = [
  { part = "crank", t = 0.0, turn = [0, 0, 0] },
  { part = "crank", t = 2.0, turn = [360, 0, 0] },
""" + "\n".join(keys) + """
]

# lit: its fire burns and the water is not boiling yet; turning: its shaft turns it, its fire out; working: both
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
    return m.write("copper", "a stone firebox, a bronze drum with its chimney, and a cylinder turning a crank and a flywheel", more=more)


if __name__ == "__main__":
    files = water_wheel() + wooden_shaft() + crusher() + portable_boiler()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
