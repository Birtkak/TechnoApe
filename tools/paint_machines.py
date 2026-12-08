#!/usr/bin/env python3
"""The first machines' models (ADR 0374): the water wheel, the wooden shaft, the crusher, the
portable boiler (ADR 0384), the gearbox and the sawmill (ADR 0397),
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
    """A roller crusher inside its one cell (a chute stands on it, ADR 0374), the wooden shaft running right through it
    along x: on the shaft an iron roller with copper teeth, in an open oak frame over a stone trough of crushed rock, and
    over it a hopper whose mouth shows the teeth go round."""
    m = Parts("crusher", w=256, turn=[0, -90, 0])
    iron = lambda key: pc.metal(key, ramp="wrought iron")
    copper = lambda key: pc.metal(key, ramp="copper nugget")
    # the trough: a stone bed with a lip front and back, crushed rock in it
    m.box((1, 0, 2), (30, 3, 28), pc.stone("bed"))
    for k, z in enumerate([2.5, 26.5]):
        m.box((1.5, 2.5, z), (29, 4, 3), pc.stone(("lip", k)))
    m.box((7, 2.75, 6), (18, 2, 20), pc.stone("crushed", "pebble"))
    for k, (x, z) in enumerate([(9, 8), (15, 22), (20, 9), (11, 18)]):
        m.box((x, 3.5, z), (3, 2, 3), pc.stone(("lump", k), "pebble"), (0, 20 + 25 * k, 0))
    # a frame at either end: two posts, a sill and a beam, and the shaft's bearing block held between two rails
    for k, x in enumerate([3, 26]):
        for n, z in enumerate([3, 26]):
            m.box((x, 2.75, z), (3, 23, 3), pc.wood(("post", k, n)))
            m.box((x - 0.5, 21, z - 0.5), (4, 2, 4), copper(("strap", k, n)))
        for n, y in enumerate([8.5, 20.5]):
            m.box((x + 0.5, y, 5.5), (2, 3, 21), pc.wood(("rail", k, n)))
        m.box((x - 0.25, 11, 11), (3, 10, 10), iron(("bearing", k)))
    # the hopper: four oak walls about an open mouth, and a board at each side sloping in over the roller
    for k, z in enumerate([2.75, 27.25]):
        m.box((2.5, 25, z), (27, 6, 2), pc.wood(("hopper side", k)))
    for k, x in enumerate([2.75, 27.25]):
        m.box((x, 25.25, 4.5), (2, 6, 23), pc.wood(("hopper end", k)))
    for k, (z, a) in enumerate([(3.5, 40), (20.5, -40)]):
        m.box((4.5, 25.5, z), (23, 1, 8), pc.wood(("board", k)), (a, 0, 0))
    # driven from the side: an iron housing where that shaft goes in
    for side, z in [("+x", 0), ("-x", 29)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((12, 12, z), (8, 8, 3), iron(("side housing", side)))
    # the shaft, as `wooden_shaft` draws it, so a run of shafts goes on through, and the roller on it
    m.part("shaft", [4, 4, 4])
    m.box((0, 13, 13), (32, 6, 6), pc.wood("crusher shaft"))
    m.box((0.5, 13, 13), (31, 6, 6), pc.wood("crusher shaft corners"), (45, 0, 0))
    for k, x in enumerate([1, 30]):
        m.box((x, 12, 12), (1, 8, 8), iron(("collar", k)))
    m.box((7, 10, 10), (18, 12, 12), iron("roller"))
    m.box((7.5, 10, 10), (17, 12, 12), iron("roller corners"), (45, 0, 0))
    for k in range(8):
        for n in range(3):
            about_x(m, (3, 3, 4), 8, 45 * k, copper(("tooth", k, n)), 8 + 5.5 * n + 2.5 * (k % 2), share="crusher tooth")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("crusher coupling", side))
    return m.write("log", "the oak shaft through it, an iron roller with copper teeth, an open frame, a hopper and a stone trough", more=TURNING % (("shaft",) * 5))


def sawmill():
    """A sawmill inside its one cell (a chute stands on it), the wooden shaft running right through it along x: on the
    shaft a round toothed blade that comes up through a slit in a plank table, on an oak frame with sawdust under it."""
    m = Parts("sawmill", w=256, turn=[0, -90, 0])
    iron = lambda key: pc.metal(key, ramp="wrought iron")
    # the frame: four legs on two sills, and at either end the shaft's bearing between two rails
    for k, x in enumerate([2, 27]):
        m.box((x - 0.5, 0, 1), (4, 3, 30), pc.wood(("sill", k)))
        for n, z in enumerate([2, 27]):
            m.box((x, 2.75, z), (3, 20, 3), pc.wood(("leg", k, n)))
        m.box((x + 0.5, 9, 4.5), (2, 3, 23), pc.wood(("rail", k)))
        m.box((x, 11.5, 11), (3, 10, 10), iron(("bearing", k)))
    # sawdust, heaped under the blade
    m.box((8, 0, 8), (16, 1, 16), pc.wood("sawdust"))
    m.box((11, 0.75, 11), (10, 1, 11), pc.wood("sawdust heap"), (0, 20, 0))
    # the table: a wide plank either side of the blade, joined before and behind it, and an iron fence to push along
    for k, x in enumerate([1.25, 17.75]):
        m.box((x, 22.5, 1), (13, 2, 30), pc.wood(("table", k)))
    for k, z in enumerate([0.75, 30.25]):
        m.box((14, 22.75, z), (4, 2, 1), pc.wood(("table end", k)))
    m.box((24, 24.25, 2), (2, 3, 28), iron("fence"))
    # driven from the side: an iron housing where that shaft goes in
    for side, z in [("+x", 0), ("-x", 29)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((12, 12, z), (8, 8, 3), iron(("side housing", side)))
    # the shaft, as `wooden_shaft` draws it, and the blade on it: two crossed plates and its teeth
    m.part("shaft", [4, 4, 4])
    m.box((0, 13, 13), (32, 6, 6), pc.wood("sawmill shaft"))
    m.box((0.5, 13, 13), (31, 6, 6), pc.wood("sawmill shaft corners"), (45, 0, 0))
    for k, x in enumerate([1, 30]):
        m.box((x, 12, 12), (1, 8, 8), iron(("collar", k)))
    m.box((13, 11.5, 11.5), (6, 9, 9), iron("hub"))
    copper = lambda key: pc.metal(key, ramp="copper nugget")
    m.box((15.5, 7, 7), (1, 18, 18), copper("blade"))
    m.box((15.25, 7, 7), (1, 18, 18), copper("blade corners"), (45, 0, 0))
    for k in range(16):
        about_x(m, (1, 2, 3), 12.5, 22.5 * k + 11.25, copper(("saw tooth", k)), 15.4, share="saw tooth")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("sawmill coupling", side))
    return m.write("log", "the oak shaft through it, a toothed copper blade on it up through a plank table, an oak frame", more=TURNING % (("shaft",) * 5))


def gearbox():
    """A gearbox inside its one cell: an open oak frame with iron corners round two short oak axles crossed in an iron
    hub, along the model's z and x, with a pegged cog on each that meet at a corner. An axle runs out to the cell's side
    only where a shaft is joined there."""
    m = Parts("gearbox", w=256)
    iron = lambda key: pc.metal(key, ramp="wrought iron")
    copper = lambda key: pc.metal(key, ramp="copper nugget")
    # the frame: four posts, rails round its foot and its head, and on each side the axle's bearing between two uprights
    for k, (x, z) in enumerate([(3, 3), (25, 3), (3, 25), (25, 25)]):
        m.box((x, 0, z), (4, 28, 4), pc.wood(("post", k)))
        m.box((x - 0.5, 23.5, z - 0.5), (5, 3, 5), iron(("strap", k)))
    for k, y in enumerate([2, 23.75]):
        for n, o in enumerate([3.5, 25.5]):
            m.box((6.5, y, o), (19, 3, 3), pc.wood(("rail x", k, n)))
            m.box((o, y, 6.5), (3, 3, 19), pc.wood(("rail z", k, n)))
    for n, o in enumerate([4, 26]):
        m.box((14, 4.5, o), (4, 7, 2), pc.wood(("stand x", n)))
        m.box((o, 4.5, 14), (2, 7, 4), pc.wood(("stand z", n)))
        m.box((12, 11.25, o - 0.5), (8, 9, 3), iron(("bearing x", n)))
        m.box((o - 0.5, 11.25, 12), (3, 9, 8), iron(("bearing z", n)))
    # (the hub both axles run in stands still)
    m.box((11.5, 11.5, 11.5), (9, 9, 9), iron("hub"))
    for axis in "zx":
        # a box at `u` along the axle and (across, y) about it
        def put(u, size, across, y, paint, a=0, share=None, axis=axis):
            long, wide, tall = size
            if axis == "z":
                m.box((across, y, u), (wide, tall, long), paint, (0, 0, a), share)
            else:
                m.box((u, y, across), (long, tall, wide), paint, (a, 0, 0), share)

        m.part(f"axle {axis}", [4, 4, 4])
        put(5, (22, 6, 6), 13, 13, pc.wood(("gearbox axle", axis)))
        put(5.5, (21, 6, 6), 13, 13, pc.wood(("gearbox axle corners", axis)), 45)
        # the cog, near the axle's + end: two crossed plates and eight pegs on its rim
        put(22, (2, 12, 12), 10, 10, copper(("cog", axis)))
        put(22.25, (1, 12, 12), 10, 10, copper(("cog corners", axis)), 45)
        for k in range(8):
            a = math.radians(45 * k + (22.5 if axis == "x" else 0))
            put(20, (3, 2, 2), 15 + 6.5 * math.cos(a), 15 + 6.5 * math.sin(a), pc.wood(("peg", axis, k)), share=f"gearbox peg {axis}")
        # joined: the axle goes on to the cell's side, with its collar and coupling
        for side, u, c, f in [("-", 0, 1, 0), ("+", 26, 28, 31)]:
            m.part(f"link{side}{axis}", [4, 4, 4], parent=f"axle {axis}")
            put(u, (6, 6, 6), 13, 13, pc.wood(("gearbox end", side, axis)))
            put(c, (3, 8, 8), 12, 12, iron(("gearbox collar", side, axis)))
            put(f, (1, 5, 5), 13.5, 13.5, iron(("gearbox coupling", side, axis)))
    more = """
# working: both axles turn as the shafts joined to them do
[[clip]]
name = "turn"
length = 4.0
loop = true
key = [
  { part = "axle z", t = 0.0, turn = [0, 0, 0] },
  { part = "axle z", t = 4.0, turn = [0, 0, 360] },
  { part = "axle x", t = 0.0, turn = [0, 0, 0] },
  { part = "axle x", t = 4.0, turn = [360, 0, 0] },
]

[[state]]
name = "working"
clip = "turn"
"""
    return m.write("log", "two oak axles crossed in an iron hub, a pegged cog on each, in an open oak frame", more=more)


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
    files = water_wheel() + wooden_shaft() + crusher() + portable_boiler() + gearbox() + sawmill()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
