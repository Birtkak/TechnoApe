#!/usr/bin/env python3
"""The first machines' models (ADR 0374): the water wheel, the wooden shaft, the crusher, the
portable boiler (ADR 0384), the gearbox and the sawmill (ADR 0398), the trip hammer, the wire drawer, the bellows and the blast furnace (ADR 0399), the chute,
painted boxes at 32 px a metre in tools/paint_clutter.py's style, each with a part that moves in its `working` state
(the server tells clients which shafts turn). Every file goes on data/drafts.txt.

    python -I tools/paint_machines.py

The boxes of an axle (the wheel, the shaft) are laid along x, and its body turned a quarter about y onto the model's
z: a block's turn points the model's +z along `edit::TURNS` (client `models::turned`), the way its axle joins
(`shaft::axis`). Pre-turn +x is then the model's +z.

Connected looks: a part named `link+x`, `link-x`, `link+z` or `link-z` (the side of the model as drawn at turn 0;
under it, its children too) is drawn only while the neighbour on that side is joined to this block
(`engine::links::linked`): a shaft's coupling where it meets the next, the crusher's bearing where a shaft drives it.
`link+y` and `link-y` are over and under it; `open+y` and so on are drawn only while that neighbour is not joined.
"""
import math
import re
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

    def box(self, at, size, paint, turn=(0, 0, 0), share=None, sides=None):
        n = len(self.boxes)
        super().box(at, size, paint, turn, share, sides)
        self.of += [self.parts[-1][0]] * (len(self.boxes) - n)

    def write(self, colours, note, item=None, more=""):
        path = OUT / f"{self.name}.toml"
        # what the file has after its boxes (clips, states, and the sounds, effects and points added by hand) is kept; take it out there
        # to have this script's again
        kept = re.search(r"(?:^#[^\n]*\n)*^\[\[(?!part).*", path.read_text(encoding="utf-8"), re.M | re.S) if path.exists() else None
        more = "\n" + kept[0] if kept else more
        files = super().write(colours, note, item)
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


# The machines' one look (ADR 0477; the developer, 2026-12-16: "have this style be the default"): every painting in pixels of two, a plate
# calm in its middle with a lit edge and a dark foot, rivets in its corners where it is large, the steel boiler's greys for iron and steel.
STEEL = ["coal lump r1", "coal lump r3", "boiler casing dark", "boiler casing shade", "boiler casing", "boiler casing lit", "boiler casing light", "boiler casing light"]


def tone(ramp, t):
    """Tone `t` (0 to 7) of `ramp`, iron and steel the casing's."""
    return STEEL[min(7, max(0, int(round(t))))] if ramp in ("wrought iron", "steel") else pc.R(ramp, t)


def cells(x, y, w, h):
    """Where a pixel is in the face's grid of twos, and the grid's size."""
    return x // 2, y // 2, (w + 1) // 2, (h + 1) // 2


def metal(key, ramp="copper nugget", base=None):
    """A metal plate or bar, its calm middle at tone `base`."""
    base = base or {"steel": 4.8, "wrought iron": 4.0}.get(ramp, 4.0)

    def p(face, x, y, w, h):
        i, j, n, k = cells(x, y, w, h)
        t = base + {"top": 0.8, "bottom": -1.2}.get(face, 0.0)
        ring = min(i, n - 1 - i, j, k - 1 - j)
        if min(n, k) >= 3 and ring == 0:
            t += 1.2 if j == 0 or i == 0 and j < k - 1 else -1.2
        elif min(n, k) >= 7 and ring == 2 and min(i, n - 1 - i) == 2 and min(j, k - 1 - j) == 2:
            t -= 2.0
        elif min(n, k) < 3 and k > 2 and n < 3 and j in (0, k - 1):
            t += 1.0 if j == 0 else -1.0
        elif min(n, k) < 3 and k <= 2 and k > 1 and j == k - 1:
            t -= 1.0
        return tone(ramp, t)
    return p


def wood(key, plank=0):
    """Sawn oak: calm, a lit edge and a dark one along it, a short streak of grain here and there, a seam every `plank` px across a top."""
    def p(face, x, y, w, h):
        i, j, n, k = cells(x, y, w, h)
        a, b, long = (i, j, k) if w >= h else (j, i, n)
        t = 4.2 + {"top": 0.8, "bottom": -1.6}.get(face, 0.0)
        if plank and face == "top":
            return pc.R("bench wood", t - (2.0 if j % max(1, plank // 2) == plank // 2 - 1 else 0.0))
        if long >= 3:
            t += 0.9 if b == 0 else -1.1 if b == long - 1 else 0.0
        if pc.rnd(key, face, a // 3, b) > 0.84:
            t -= 0.8
        return pc.R("bench wood", t)
    return p


def stone(key, ramp="pebble"):
    """A dressed stone: calm, a lit top edge and a dark foot, a few pits."""
    def p(face, x, y, w, h):
        i, j, n, k = cells(x, y, w, h)
        t = 4.0 + {"top": 0.8, "bottom": -1.6}.get(face, 0.0) + (0.9 if j == 0 and k > 1 else -1.0 if j == k - 1 and k > 1 else 0.0)
        return pc.R(ramp, t - (1.2 if pc.rnd(key, face, i, j) > 0.88 else 0.0))
    return p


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
        m.box((x, 12, 12), (3, 8, 8), wood(("bearing", k)))
    m.part("wheel", [4, 4, 4])
    m.box((0, 14.5, 14.5), (32, 3, 3), wood("axle"))
    m.box((12, 12, 12), (8, 8, 8), metal("hub", ramp="wrought iron"))
    for side, x in enumerate([3, 27]):
        for k in range(8):
            about_x(m, (2, 3, 25), 31, 45 * k + 22.5, wood(("felloe", side, k)), x, radial=False, share="felloe")
        for k in range(4):
            about_x(m, (2, 2, 26), 15, 90 * k, wood(("spoke", side, k)), x, share="spoke")
    for k in range(8):
        about_x(m, (26, 2, 12), 27, 45 * k + 22.5, wood(("paddle", k), 4), 3, share="paddle")
    # joined: an iron coupling flange on the axle's end, outside the bearing, turning with it
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="wheel")
        coupling(m, x, ("wheel coupling", side))
    return m.write("log", "an undershot wheel of oak, two rims, spokes and eight paddles", more=TURNING % (("wheel",) * 5))


def wooden_shaft():
    """An octagonal oak axle along x, an iron collar at each end where it meets the next, and a bolted coupling flange at either end."""
    m = Parts("wooden shaft", turn=[0, -90, 0])
    m.part("shaft", [4, 4, 4])
    axle(m, "shaft")
    for k, x in enumerate([1, 28]):
        m.box((x, 12, 12), (3, 8, 8), metal(("collar", k), ramp="wrought iron"))
    # joined: a bolted coupling flange at that end, turning with the shaft
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("shaft coupling", side))
    return m.write("log", "an octagonal oak axle with iron collars and a coupling", more=TURNING % (("shaft",) * 5))


def coupling(m, x, key):
    """A square iron flange 1 px thick at `x` on the axle (y 16, z 16), wider than the iron band (painted boxes cost a
    quad a pixel, and every model shares `MAX_MQUADS`)."""
    m.box((x, 13.5, 13.5), (1, 5, 5), metal(key, ramp="wrought iron"))


def crusher():
    """A roller crusher inside its one cell (a chute stands on it, ADR 0374), the wooden shaft running right through it
    along x: on the shaft an iron roller with copper teeth, in an open oak frame over a stone trough of crushed rock, and
    over it a hopper whose mouth shows the teeth go round."""
    m = Parts("crusher", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(key, ramp="wrought iron")
    copper = lambda key: metal(key, ramp="copper nugget")
    # the trough: a stone bed with a lip front and back, crushed rock in it
    m.box((1, 0, 2), (30, 3, 28), stone("bed"))
    for k, z in enumerate([2.5, 26.5]):
        m.box((1.5, 2.5, z), (29, 4, 3), stone(("lip", k)))
    m.box((7, 2.75, 6), (18, 2, 20), stone("crushed", "pebble"))
    for k, (x, z) in enumerate([(9, 8), (15, 22), (20, 9), (11, 18)]):
        m.box((x, 3.5, z), (3, 2, 3), stone(("lump", k), "pebble"), (0, 20 + 25 * k, 0))
    # a frame at either end: two posts, a sill and a beam, and the shaft's bearing block held between two rails
    for k, x in enumerate([3, 26]):
        for n, z in enumerate([3, 26]):
            m.box((x, 2.75, z), (3, 23, 3), wood(("post", k, n)))
            m.box((x - 0.5, 21, z - 0.5), (4, 2, 4), copper(("strap", k, n)))
        for n, y in enumerate([8.5, 20.5]):
            m.box((x + 0.5, y, 5.5), (2, 3, 21), wood(("rail", k, n)))
        m.box((x - 0.25, 11, 11), (3, 10, 10), iron(("bearing", k)))
    # the hopper: four oak walls about an open mouth, and a board at each side sloping in over the roller
    for k, z in enumerate([2.75, 27.25]):
        m.box((2.5, 25, z), (27, 6, 2), wood(("hopper side", k)))
    for k, x in enumerate([2.75, 27.25]):
        m.box((x, 25.25, 4.5), (2, 6, 23), wood(("hopper end", k)))
    for k, (z, a) in enumerate([(3.5, 40), (20.5, -40)]):
        m.box((4.5, 25.5, z), (23, 1, 8), wood(("board", k)), (a, 0, 0))
    # driven from the side: an iron housing where that shaft goes in
    for side, z in [("+x", 0), ("-x", 29)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((12, 12, z), (8, 8, 3), iron(("side housing", side)))
    # the shaft, as `wooden_shaft` draws it, so a run of shafts goes on through, and the roller on it
    m.part("shaft", [4, 4, 4])
    axle(m, "crusher shaft")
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


def ground(size):
    """A round saw's plate, painted on a square of `size` px about its middle: calm iron in rings, a dark groove, and a
    bright ground band at the rim; its thin edges bright. By the distance from the middle alone, so crossed plates make
    one disc."""
    def p(face, x, y, w, h):
        if min(w, h) < size:
            return tone("wrought iron", 6)
        r = math.hypot(x + 0.5 - w / 2, y + 0.5 - h / 2)
        t = 6 if r > 0.5 * size else 2.6 if abs(r - 0.39 * size) < 0.5 else 4.6 - 0.8 * (r < 0.3 * size)
        return tone("wrought iron", t)
    return p


def sawmill():
    """A sawmill inside its one cell (a chute stands on it), the wooden shaft running right through it along x: on the
    shaft a thick round iron blade with sharp copper teeth that comes up through a slit in a plank table, on an oak frame with sawdust under it."""
    m = Parts("sawmill", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(key, ramp="wrought iron")
    # the frame: four legs on two sills, and at either end the shaft's bearing between two rails
    for k, x in enumerate([2, 27]):
        m.box((x - 0.5, 0, 1), (4, 3, 30), wood(("sill", k)))
        for n, z in enumerate([2, 27]):
            m.box((x, 2.75, z), (3, 18, 3), wood(("leg", k, n)))
        m.box((x + 0.5, 9, 4.5), (2, 3, 23), wood(("rail", k)))
        m.box((x, 11.75, 12), (3, 8, 8), iron(("bearing", k)))
    # sawdust, heaped under the blade
    m.box((8, 0, 8), (16, 1, 16), wood("sawdust"))
    m.box((11, 0.75, 11), (10, 1, 11), wood("sawdust heap"), (0, 20, 0))
    # the table: a wide plank either side of the blade, joined before and behind it, and an iron fence to push along
    for k, x in enumerate([1.25, 17.75]):
        m.box((x, 20.5, 1), (13, 2, 30), wood(("table", k)))
    for k, z in enumerate([0.75, 30.25]):
        m.box((14, 20.75, z), (4, 2, 1), wood(("table end", k)))
    m.box((26, 22.25, 2), (2, 2, 28), iron("fence"))
    # driven from the side: an iron housing where that shaft goes in
    for side, z in [("+x", 0), ("-x", 29)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((12, 12, z), (8, 8, 3), iron(("side housing", side)))
    # the shaft, as `wooden_shaft` draws it, and the blade on it: two crossed plates and its teeth
    m.part("shaft", [4, 4, 4])
    axle(m, "sawmill shaft")
    for k, x in enumerate([1, 30]):
        m.box((x, 12, 12), (1, 8, 8), iron(("collar", k)))
    for k in range(2):
        m.box((14 + k / 8, 12, 12), (4, 8, 8), iron(("hub", k)), (45 * k, 0, 0))
    # (four plates a sixteenth turn apart, a hair apart along the shaft so no two faces flicker on one plane)
    for k in range(4):
        m.box((14.85 + k / 10, 7, 7), (2, 18, 18), ground(18), (22.5 * k, 0, 0), share="blade")
    # the teeth, thicker than the plate: each a block leant so its front corner is a sharp point 15 px out and its back
    # sinks into the plate, pointing the way it turns (+y towards +z, so towards a smaller angle)
    lean, long, deep = 30, 6, 4
    for k in range(16):
        a = 22.5 * k
        at = lambda r, d: (r * math.sin(math.radians(d)), r * math.cos(math.radians(d)))
        tip, back, down = at(15, a), at(long / 2, a - 90 + lean), at(deep / 2, a + lean)
        y, z = 16 + tip[0] - back[0] - down[0], 16 + tip[1] - back[1] - down[1]
        m.box((14.5 + 0.1 * (k % 2), y - deep / 2, z - long / 2), (3, deep, long), flat("copper nugget", 4.4), (90 - lean - a, 0, 0), share="saw tooth")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("sawmill coupling", side))
    return m.write("log", "the oak shaft through it, a thick iron blade with sharp copper teeth on it up through a plank table, an oak frame", more=TURNING % (("shaft",) * 5))


def trip_hammer():
    """A trip hammer about 2 m long (the developer, 2026-12-08: a model may leave its block), the wooden shaft running through
    its cell along x: three iron cams on the shaft lift an oak helve from under, hung between two posts behind it; past the
    top of a cam the helve drops and its iron head strikes the anvil before the shaft, three strikes a turn. Over its own
    cell it stays under the top, where a chute stands."""
    m = Parts("trip hammer", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(key, ramp="wrought iron")
    copper = lambda key: metal(key, ramp="copper nugget")
    reach, hang = 10.0, (28.5, -7.0)  # a cam's tip from the axle; the helve's pin (y, z)
    half, rest = 2.5, 13.0  # half the helve's thickness; its slope down to the head lying on the anvil, degrees
    # two long sills with cross beams, and on each sill the shaft's bearing
    for k, x in enumerate([2, 26]):
        m.box((x, 0, -14), (4, 4, 31), wood(("sill back", k)))
        m.box((x, 0, 17), (4, 4, 31), wood(("sill front", k)))
        m.box((x + 0.25, 3.75, 10), (3, 8, 12), wood(("bearing block", k)))
        m.box((x, 11.5, 11.5), (4, 9, 9), iron(("bearing", k)))
    for k, z in enumerate([-12, 5, 24]):
        m.box((5.5, 0.5, z), (21, 3, 4), wood(("cross beam", k)))
    # the two posts the helve hangs between, each with a brace before it, and its pin through them
    for k, x in enumerate([5, 22]):
        m.box((x, 2.75, -11), (5, 31, 8), wood(("hammer post", k)))
        m.box((x - 0.5, 33, -11.5), (6, 2, 9), copper(("post cap", k)))
        m.box((x - 0.4, 8, -11.4), (6, 2, 9), iron(("post band", k)))
    m.box((3, hang[0] - 2, hang[1] - 2), (26, 4, 4), iron("pin"))
    # the anvil on its banded oak stump, before the cams' reach
    m.box((7, 0.25, 32), (18, 7, 16), wood("stump"))
    m.box((6.5, 4, 31.5), (19, 2, 17), copper("stump band"))
    m.box((11, 6.75, 35), (10, 3, 10), iron("anvil waist"))
    m.box((8, 9.5, 33), (16, 3, 14), iron("anvil"))
    # driven from the side: an iron housing where that shaft goes in
    for side, z in [("+x", 0), ("-x", 29)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((12, 12, z), (8, 8, 3), iron(("side housing", side)))
    # the helve, drawn at rest (sloping to the head), and the head, drawn level as it strikes
    m.part("helve", [4, hang[0] / 4, hang[1] / 4])
    slope = math.radians(rest)

    def along(d, size, paint, up=0.0):
        """A box about the helve's line, its middle `d` px from the pin, `up` off the line."""
        y = hang[0] - d * math.sin(slope) + up * math.cos(slope)
        z = hang[1] + d * math.cos(slope) + up * math.sin(slope)
        m.box((16 - size[0] / 2, y - size[1] / 2, z - size[2] / 2), size, paint, (rest, 0, 0))

    along(9, (7, 5, 28), wood("helve back"))
    along(37, (7, 5, 28), wood("helve front"))
    along(0, (9, 7, 7), iron("eye"))
    along(25.5, (8, 6, 12), iron("shoe"), 0.5)
    along(38, (8, 6, 2), copper("helve band"))
    m.box((8.5, 12.5, 35.5), (15, 12, 9), iron("head"))
    m.box((8, 14, 35), (16, 2, 10), copper("head band"))
    # the shaft, as `wooden_shaft` draws it, and the cams on it
    m.part("shaft", [4, 4, 4])
    axle(m, "hammer shaft")
    for k, x in enumerate([1, 30]):
        m.box((x, 12, 12), (1, 8, 8), iron(("collar", k)))
    for k in range(3):
        about_x(m, (5, 4, 7), reach - 3.5, 120 * k + 180, iron(("cam", k)), 13.5, share="cam")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("hammer coupling", side))

    # the helve's slope with a cam's tip at `a` degrees under it (the shaft turns 90 degrees a second, towards a smaller
    # angle), or at rest; at the top it lets go, and falls in FALL seconds (the tip it leaves is hidden in the helve)
    def held(a):
        dy, dz = hang[0] - 16 - reach * math.sin(math.radians(a)), 16 + reach * math.cos(math.radians(a)) - hang[1]
        return min(rest, math.degrees(math.atan2(dy, dz) - math.asin(half / math.hypot(dy, dz))))
    FALL = 0.22
    lift, keys, strikes = [(t / 30, held(180 - 3 * t)) for t in range(41)], [], []
    top = min(range(41), key=lambda i: lift[i][1])
    beat = [p for i, p in enumerate(lift[:top + 1]) if i % 3 == 0 or i == top]
    beat += [(lift[top][0] + FALL * f, lift[top][1] + (rest - lift[top][1]) * f * f) for f in (0.4, 0.7, 1.0)]
    for k in range(3):
        keys += [(round(t + k * 4 / 3, 3), round(a - rest, 2)) for t, a in beat]
        strikes.append(round(beat[-1][0] + k * 4 / 3, 3))
    keys.append((4.0, keys[0][1]))
    text = TURNING % (("shaft",) * 5)
    rows = "".join(f'  {{ part = "helve", t = {t}, turn = [{a}, 0, 0] }},\n' for t, a in keys)
    ring = ", ".join(f'{{ t = {t}, sound = "hammer.strike", point = "anvil" }}' for t in strikes)
    text = text.replace("]\n\n[[state]]", rows + f"]\nevent = [{ring}]\n\n[[state]]")
    text += '\n[[point]]\nname = "anvil"\npart = "body"\nat = [4, 3, 10]\n'
    return m.write("log", "the oak shaft through it, three iron cams on it, an oak helve with an iron head, an anvil on a stump", more=text)


def wound(face, x, y, w, h):
    """Wire laid turn by turn on a drum along x: a bright crest and a dark gap, pixel about."""
    return pc.R("copper nugget", 5.2 - 2.0 * (x % 2) + 0.5 * pc.rnd("wound", face, x, y))


def disc(m, x, thick, across, paint, middle, share):
    """A round of `across` px about x through `middle` (y, z): four bars an eighth turn apart make an octagon (a hair apart
    along x, so no two faces flicker on one plane)."""
    wide = round(across * math.tan(math.pi / 8))
    for k in range(4):
        m.box((x + 0.06 * k, middle[0] - wide / 2, middle[1] - across / 2), (thick, wide, across), paint, (45 * k, 0, 0), share=share)


def wire_drawer():
    """A wire drawer about 2 m long, the wooden shaft running through its cell along x: on the shaft an oak drum wound with
    bright wire, which it pulls over its top from behind, through an upright iron die, off a reel of thick copper. Over
    its own cell it stays under the top, where a chute stands."""
    m = Parts("wire drawer", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(key, ramp="wrought iron")
    copper = lambda key: metal(key, ramp="copper nugget")
    reel = (18.5, -20.0)  # its axle (y, z): its coil's top on the wire's line, as the drum's
    line = 24.5
    # two long sills with cross beams, and on each sill the shaft's bearing
    for k, x in enumerate([2, 26]):
        m.box((x, 0, -30), (4, 4, 31), wood(("drawer sill back", k)))
        m.box((x, 0, 1), (4, 4, 30), wood(("drawer sill front", k)))
        m.box((x + 0.25, 3.75, 10), (3, 8, 12), wood(("drawer bearing block", k)))
        m.box((x, 11.5, 11.5), (4, 9, 9), iron(("bearing", k)))
        # the reel's stand
        m.box((x + 0.25, 3.75, reel[1] - 3), (3, 18, 6), wood(("reel post", k)))
        m.box((x - 0.25, reel[0] - 2.5, reel[1] - 3.5), (4, 5, 7), iron(("reel bearing", k)))
    for k, z in enumerate([-29, -8.5, 26]):
        m.box((5.5, 0.5, z), (21, 3, 4), wood(("drawer beam", k)))
    # the die: an iron plate in an oak frame capped with copper, a bright mouth where the wire goes through
    for k, x in enumerate([5, 23]):
        m.box((x, 3.25, -8.75), (4, 28, 5), wood(("die post", k)))
    m.box((4.5, 31, -9.25), (23, 3, 6), copper("die cap"))
    m.box((8.5, 17, -7.75), (15, 14, 3), iron("die"))
    m.box((13.5, line - 2.5, -8.75), (5, 5, 5), copper("die mouth"))
    # driven from the side: an iron housing where that shaft goes in
    for side, z in [("+x", 0), ("-x", 29)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((12, 12, z), (8, 8, 3), iron(("side housing", side)))
    # the copper before the die, thick, and the wire after it, thin, each banded every 4 px so that it is seen to run: it slides a
    # band on and starts again, its ends inside the die and on the coils (the developer, 2026-12-08: "the wire does not move")
    def banded(face, x, y, w, h):
        along = x if w > h else y
        return pc.R("copper nugget", 5.9 if along % 4 < 2 else 3.6)
    m.part("rod", [4, 4, 4])
    m.box((15, line - 1, reel[1] - 2), (2, 2, 14), banded)
    m.part("wire", [4, 4, 4])
    m.box((15.5, line - 0.5, -8), (1, 1, 22), banded)
    # the reel, turning as the drum does: its smaller coil gives the copper slower, as it comes out longer
    m.part("reel", [4, reel[0] / 4, reel[1] / 4])
    m.box((3, reel[0] - 1.5, reel[1] - 1.5), (26, 3, 3), iron("reel axle"))
    disc(m, 10, 12, 12, flat("copper nugget", 3.4), reel, "reel coil")
    for k, x in enumerate([8, 21.75]):
        disc(m, x, 2, 17, wood("reel flange"), reel, "reel flange")
    # the shaft, as `wooden_shaft` draws it, and the drum on it
    m.part("shaft", [4, 4, 4])
    axle(m, "drawer shaft")
    for k, x in enumerate([1, 30]):
        m.box((x, 12, 12), (1, 8, 8), iron(("collar", k)))
    disc(m, 9.5, 13, 17, wound, (16, 16), "drum coil")
    for k, x in enumerate([7.5, 22.25]):
        disc(m, x, 2, 22, wood("drum flange"), (16, 16), "drum flange")
        disc(m, x - 0.4, 3, 10, iron("drum hub"), (16, 16), "drum hub")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("drawer coupling", side))
    rows = "".join(f'  {{ part = "reel", t = {t}.0, turn = [{90 * t}, 0, 0] }},\n' for t in range(5))
    # (the drum's coil runs 13 px a second, the reel's 9)
    for part, n in [("rod", 9), ("wire", 13)]:
        for k in range(n):
            rows += f'  {{ part = "{part}", t = {4 * k / n:.4f}, move = [0, 0, 0] }},\n  {{ part = "{part}", t = {4 * (k + 1) / n - 0.002:.4f}, move = [0, 0, 1] }},\n'
    text = (TURNING % (("shaft",) * 5)).replace("]\n\n[[state]]", rows + "]\n\n[[state]]")
    return m.write("log", "the oak shaft through it, a drum of bright wire on it, an iron die and a reel of copper", more=text)


def boards(seed, wide=5):
    """Upright boards: grain down the face, a dark seam every `wide` px; darker at the foot."""
    def p(face, x, y, w, h):
        if face in ("top", "bottom"):
            return pc.R("bench wood", 5.0 if face == "top" else 1.8)
        return pc.R("bench wood", 2.4 if x % 6 == 5 and x < w - 1 else 4.4 - (0.8 if pc.rnd(seed, face, x // 6, y // 6) > 0.7 else 0.0) - (1.0 if y >= h - 2 else 0.0))
    return p


def mouth(face, x, y, w, h):
    """The funnel's inside from above: boards running down into a dark square hole."""
    if face != "top":
        return boards("hopper foot")(face, x, y, w, h)
    d = max(abs(x + 0.5 - w / 2), abs(y + 0.5 - h / 2))
    return pc.R("bench wood", 0 if d < 5 else 1.0 + 0.35 * (d - 5))


def chute():
    """A chute: a square pipe of upright boards in copper bands. Open at the top it ends in a funnel as wide as a chest, at
    the bottom in an iron spout; stacked, the pipe runs on through."""
    m = Parts("chute", w=256)
    copper = lambda key: metal(key, ramp="copper nugget")
    m.box((9, 0, 9), (14, 18, 14), boards("pipe"))
    m.box((8, 12, 8), (16, 2, 16), copper("pipe band"))
    m.part("open+y", [4, 4, 4])
    m.box((7, 17, 7), (18, 4, 18), boards("hopper low"))
    m.box((4.5, 20.5, 4.5), (23, 4, 23), mouth)
    for k, o in enumerate([2, 28]):
        m.box((2, 24, o), (28, 7, 2), boards(("hopper side", k)))
        m.box((o + 0.1 - 0.2 * k, 24.1, 4), (2, 7, 24), boards(("hopper end", k)))
        m.box((1.5, 26, o - 0.5 + 0.2 * k), (29, 2, 3), copper(("rim", k)))
        m.box((o - 0.6 + 0.4 * k, 26.1, 4.2), (3, 2, 23), copper(("rim end", k)))
    m.part("link+y", [4, 4, 4])
    m.box((9, 18, 9), (14, 14, 14), boards("pipe"))
    m.box((8, 28, 8), (16, 2, 16), copper("upper band"))
    m.part("open-y", [4, 4, 4])
    m.box((7.5, -0.1, 7.5), (17, 3, 17), metal("spout", ramp="wrought iron"))
    return m.write("log", "a square pipe of boards, a funnel over it and a spout under it where it is not joined")


def pleat(seed):
    """A fold of the bellows' leather: dark in the creases at its top and bottom, worn bright along its middle."""
    def p(face, x, y, w, h):
        n = 0.0
        if face in ("top", "bottom"):
            return pc.R("hide leather", 2.0 + n)
        return pc.R("hide leather", 2.2 + 2.6 * (1 - abs(y + 0.5 - h / 2) / (h / 2)) + n)
    return p


def bellows():
    """Bellows two blocks tall, the wooden shaft running through their cell along x: an eccentric iron wheel on the shaft lifts
    a rod, which pushes the lower board of a leather bag up against a fixed upper board between four posts. On the side
    where a blast furnace stands, a copper pipe brings the air down and into it."""
    m = Parts("bellows", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(key, ramp="wrought iron")
    copper = lambda key: metal(key, ramp="copper nugget")
    throw, across, board, top, folds = 5.0, 18, 38.0, 64.0, 5  # px: the wheel off its axle, its width, the lower board's middle height
    for k, x in enumerate([1, 28]):
        m.box((x - 0.5, 0, 0.5), (4, 3, 31), wood(("bellows sill", k)))
        for n, z in enumerate([1, 28]):
            m.box((x, 2.75, z), (3, 31, 3), wood(("bellows post", k, n)))
            m.box((x, 33.75, z), (3, 31, 3), wood(("bellows post top", k, n)))
        m.box((x + 0.25, 8, 3.5), (2, 3, 25), wood(("bellows rail", k)))
        m.box((x - 0.25, 11, 11.5), (3, 9, 9), iron(("bearing", k)))
    m.box((0.25, top, 0.25), (31, 3, 31), wood("upper board", 6))
    m.box((11, top + 2.75, 11), (10, 3, 10), copper("valve"))
    for k, z in enumerate([4, 25]):
        m.box((-0.25, top + 0.5, z), (32, 2, 3), iron(("board strap", k)))
    # the pipe, where a furnace stands beside them
    for side, z, out in [("+x", 0, -2.75), ("-x", 28, 27.75)]:
        m.part(f"link{side}", [4, 4, 4])
        m.box((13.5, 9, z), (5, 55, 4), copper(("pipe", side)))
        m.box((12.5, 7, out), (7, 7, 7), copper(("nozzle", side)))
        for n, y in enumerate([24, 46]):
            m.box((13, y, z - 0.25), (6, 2, 4), iron(("pipe clip", side, n)))
    # the bag: its folds between the boards, each moving its share; the lowest and the board the whole way
    keys = []

    def lifts(name, share):
        for k in range(9):
            y = throw * share * math.sin(math.radians(45 * k)) / 4
            keys.append(f'  {{ part = "{name}", t = {0.5 * k}, move = [0, {round(y, 3)}, 0] }},')
    rise = (top - board - 2) / folds
    for k in range(folds):
        share = 1 - k / folds
        m.part(f"fold {k}", [4, 4, 4])
        # (a hair narrower each, so the folds pushed into each other share no face)
        m.box((5 + 0.15 * k, board + 2.5 + rise * k, 5 + 0.15 * k), (22, 3, 22), pleat(("fold", k)))
        m.box((7.5 + 0.15 * k, board + 1.5 + rise * k, 7.5 + 0.15 * k), (17, 7, 17), lambda face, x, y, w, h: pc.R("hide leather", 0.6))
        lifts(f"fold {k}", share)
    m.part("board", [4, 4, 4])
    m.box((4.25, board, 4.25), (23, 2, 23), wood("lower board", 6))
    foot = 16 + across / 2
    m.box((14, foot + 1, 14), (4, int(board - foot - 1), 4), iron("rod"))
    m.box((12, foot, 10), (8, 2, 12), iron("rod foot"))
    lifts("board", 1)
    # the shaft, as `wooden_shaft` draws it, and the eccentric wheel on it, its high side to -z at the start, so on top a quarter turn later
    m.part("shaft", [4, 4, 4])
    axle(m, "bellows shaft")
    for k, x in enumerate([0.75, 30.25]):
        m.box((x, 12, 12), (1, 8, 8), iron(("collar", k)))
    disc(m, 13.5, 5, across, iron("eccentric"), (16, 16 - throw), "eccentric")
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        coupling(m, x, ("bellows coupling", side))
    text = (TURNING % (("shaft",) * 5)).replace("]\n\n[[state]]", "\n".join(keys) + '\n]\nevent = [{ t = 3.2, sound = "bellows.puff", point = "bag" }]\n\n[[state]]')
    text += '\n[[point]]\nname = "bag"\npart = "body"\nat = [4, 12, 4]\n'
    return m.write("log", "the oak shaft through them, an eccentric wheel, a leather bag between two boards on four posts", more=text)


def bricks(seed):
    """Fired bricks, 8 by 4 px, each its own tone, in dark joints; sooty toward the top."""
    def p(face, x, y, w, h):
        row = y // 4
        along = x + 4 * (row % 2)
        if y % 4 == 3 or along % 8 == 7:
            return pc.R("brick", 1.0)
        return pc.R("brick", 3.6 + 1.1 * pc.rnd(seed, face, along // 8, row) + (0.6 if y % 4 == 0 else 0))
    return p


def embers(seed):
    """A hearth's mouth: black round its edge, banked coals in it, a few red, more of them low."""
    def p(face, x, y, w, h):
        if min(x, w - 1 - x, y) < 1:
            return pc.R("coal lump", 0.5)
        hot = pc.rnd(seed, face, x // 2, y // 2) < 0.15 + 0.5 * y / h
        return pc.R("ember", 2.5 + 3.0 * pc.rnd(seed, face, x // 2, y // 2) * y / h) if hot else pc.R("coal lump", 1.0 + pc.rnd(seed, face, x // 2, y // 2))
    return p


def blast_furnace():
    """A blast furnace over two blocks tall: a square brick hearth on a stone foot, a glowing arch on each side, bound with
    iron; over it a stack in three courses to a glowing throat. Bellows beside it: an iron plate on that arch for their
    nozzle. A chute over it stands in the stack's place, on an iron lid."""
    m = Parts("blast furnace", w=256)
    iron = lambda key: metal(key, ramp="wrought iron")
    m.box((0.5, 0, 0.5), (31, 5, 31), pc.stones("furnace foot"))
    m.box((2, 4.75, 2), (28, 26, 28), bricks("hearth"))
    for k, x in enumerate([1.5, 27.5]):
        for n, z in enumerate([1.5, 27.5]):
            m.box((x, 4.5, z), (3, 26, 3), iron(("corner", k, n)))
    m.box((1.25, 22, 1.25), (29, 3, 29), iron("hearth band"))
    for k in range(4):
        # (an arch of stone and its mouth, about the cell's middle to each side)
        a = math.radians(90 * k)
        for (w, h, out, y, paint) in [(14, 14, 14.4, 5, pc.stones(("arch", k))), (10, 10, 14.7, 5.25, embers(("mouth", k)))]:
            cx, cz = 16 + out * math.sin(a), 16 + out * math.cos(a)
            m.box((cx - w / 2, y, cz - 0.5), (w, h, 1), paint, (0, 90 * k, 0))
    for side, (x, z) in {"+x": (1, 0), "-x": (-1, 0), "+z": (0, 1), "-z": (0, -1)}.items():
        m.part(f"link{side}", [4, 4, 4])
        m.box((16 + 15 * x - (1 if x else 6), 4.75, 16 + 15 * z - (1 if z else 6)), (2 if x else 12, 12, 2 if z else 12), iron(("tuyere", side)))
    m.part("open+y", [4, 4, 4])
    for k, (y, h, w) in enumerate([(30.5, 14, 24), (44.25, 14, 20), (58, 12, 16)]):
        m.box((16 - w / 2, y, 16 - w / 2), (w, h, w), bricks(("stack", k)))
        m.box((15.5 - w / 2, y + h - 3, 15.5 - w / 2), (w + 1, 2, w + 1), iron(("stack band", k)))
    m.box((7, 69.5, 7), (18, 3, 18), lambda face, x, y, w, h: pc.throat("stack throat")(face, x, y, w, h) if face == "top" else pc.stones("crown")(face, x, y, w, h))
    m.part("link+y", [4, 4, 4])
    m.box((5, 30.5, 5), (22, 1, 22), iron("lid"))
    more = """
# the throat's coals, and over them (ADR 0050)
[[point]]
name = "flame"
part = "body"
at = [4, 18.2, 4]

[[point]]
name = "chimney"
part = "body"
at = [4, 19, 4]

[[point]]
name = "hearth"
part = "body"
at = [4, 3, -0.5]

# working: a fire in the throat and smoke over it, it roars and glows warm
[[state]]
name = "working"
effects = [{ effect = "fire", point = "flame" }, { effect = "smoke", point = "chimney" }]
sound = "furnace.burn"
light = { point = "hearth", colour = "lamp", strength = 1.2 }
"""
    return m.write("clay", "a brick hearth with glowing arches bound in iron, and a stack over it", more=more)


def flat(ramp, t):
    """One calm metal: its wide faces at tone `t`, its thin edges by the light they get, a little uneven."""
    def p(face, x, y, w, h):
        return tone(ramp, t + {"top": 1.0, "bottom": -1.4}.get(face, 0))
    return p


def rim(size, ramp, hollow):
    """A wheel's disc on a square of `size` px: a bright rim, a dark groove, and (`hollow`) the dark between four spokes."""
    def p(face, x, y, w, h):
        if w != size or h != size:
            return pc.R(ramp, 3)
        dx, dy = abs(x + 0.5 - size / 2), abs(y + 0.5 - size / 2)
        r, out = math.hypot(dx, dy), size / 2
        if hollow and out * 0.42 < r < out * 0.8 and min(dx, dy) > 0.9:
            return tone("wrought iron", 0)
        return pc.R(ramp, 1.4 if abs(r - out * 0.8) < 0.6 else 4.6 if r > out * 0.8 else 3.4)
    return p


def socket(size):
    """A shaft's socket: an iron flange with a bright edge, four copper bolts, and a square hole in the middle."""
    def p(face, x, y, w, h):
        if w != size or h != size:
            return tone("wrought iron", 3.5)
        dx, dy = abs(x + 0.5 - size / 2), abs(y + 0.5 - size / 2)
        if max(dx, dy) < 3:
            return tone("wrought iron", 0)
        if max(dx, dy) < 4:
            return tone("wrought iron", 6.5)
        return pc.R("copper nugget", 5) if dx > size / 2 - 1.2 and dy > size / 2 - 1.2 else tone("wrought iron", 4.4)
    return p


def aged(face, x, y, w, h):
    """A bar of a machine's frame: the light rim of a hatch, dark along its foot."""
    i, j, n, k = cells(x, y, w, h)
    b, across = (j, k) if w >= h else (i, n)
    return CASING_TONES["m" if b == across - 1 and across > 1 or face == "bottom" else "L" if face == "top" else "l"]


def gearbox():
    """A cube of clockwork inside its one cell (the developer's picture, 2026-12-08), every wheel solid, 3 px thick: an old
    copper frame with iron corners round dark works; on each side a large wheel on the axle to that side, an iron socket at
    its middle where a shaft goes in, and two small wheels it drives; on top a train of five wheels in two tiers."""
    m = Parts("gearbox", w=256)
    iron = lambda key: metal(key, ramp="wrought iron")
    m.box((6.5, 1.5, 6.5), (19, 24, 19), lambda face, x, y, w, h: tone("wrought iron", 0.9 * (pc.rnd("works", face, x, y) > 0.7)))
    for x in [2.5, 26.5]:
        for z in [2.5, 26.5]:
            m.box((x, 3.75, z), (3, 22, 3), aged, share="gearbox post")
            for y in [0, 25.5]:
                m.box((x - 0.5, y, z - 0.5), (4, 4, 4), iron("gearbox corner"), share="gearbox corner")
    for y in [0.5, 26]:
        for o in [2.5, 26.5]:
            m.box((5.5, y, o), (21, 3, 3), aged, share="gearbox rail x")
            m.box((o, y + 0.15, 5.5), (3, 3, 21), aged, share="gearbox rail z")
    keys = []

    def turns(name, axis, pivot, turn):
        """A part turning about `axis` through `pivot` (px), `turn` degrees in the clip's 4 s."""
        m.part(name, [v / 4 for v in pivot])
        end = ", ".join(str(turn if a == axis else 0) for a in "xyz")
        keys.extend([f'  {{ part = "{name}", t = 0.0, turn = [0, 0, 0] }},', f'  {{ part = "{name}", t = 4.0, turn = [{end}] }},'])

    def slab(axis, c, u, thick, w, h, paint, a=0.0, share=None):
        """A box `thick` px along `axis` from `u`, `w` by `h` about the middle `c` (across, up; for y: x, z), turned `a`."""
        p, q = c[0] - w / 2, c[1] - h / 2
        at, size, turn = {"z": ((p, q, u), (w, h, thick), (0, 0, a)), "x": ((u, q, p), (thick, h, w), (a, 0, 0)), "y": ((p, u, q), (w, thick, h), (0, a, 0))}[axis]
        m.box(at, size, paint, turn, share and f"{share} {axis}")

    def wheel(axis, c, u, out, length, teeth, ramp, thick=3, hollow=False, discs=2):
        """A solid wheel: a bar `length` px from tip to tip for each two teeth, and over them a disc of crossed squares that
        stands half a pixel out towards `out` (1 or -1). Each box lies a hair off the last, so no two faces flicker."""
        bars, wide = teeth // 2, 3 if length > 14 else 2
        for k in range(bars):
            slab(axis, c, u + 0.05 * k, thick, length, wide, flat(ramp, 3.4), 180 * k / bars, f"gearbox tooth {length} {thick} {ramp}")
        size = round(length * (0.64 if discs == 3 else 0.6))
        for k in range(discs):
            slab(axis, c, u + out * (0.6 - 0.08 * k), thick, size, size, rim(size, ramp, hollow), 90 * k / discs, f"gearbox disc {length} {thick} {ramp} {hollow}")

    for axis in "zx":
        turns(f"axle {axis}", axis, (16, 16, 16), 360)
        for out, u in [(-1, 2), (1, 26.65)]:
            wheel(axis, (16, 16), u, out, 19, 12, "bronze", discs=3)
            # the socket, standing out of the wheel
            slab(axis, (16, 16), 0.4 if out < 0 else 28.6, 3, 10, 10, socket(10), share="gearbox socket")
        # joined: the shaft's end in its socket, and an iron collar round it
        for side, u, c in [("-", 0.1, 0), ("+", 28.9, 31)]:
            m.part(f"link{side}{axis}", [4, 4, 4], parent=f"axle {axis}")
            slab(axis, (16, 16), u, 3, 6, 6, wood("gearbox end"), share="gearbox end")
            slab(axis, (16, 16), c, 1, 9, 9, iron("gearbox collar"), share="gearbox collar")
        # the small wheels, 6 teeth to the large one's 12: seen from outside one at the upper left and one at the lower
        # right, so two sides' never meet at an edge
        for side, out, u, right in [("-", -1, 2.1, -1 if axis == "z" else 1), ("+", 1, 26.8, 1 if axis == "z" else -1)]:
            for n, (across, y, ramp) in enumerate([(16 - 8.5 * right, 24.5, "copper nugget"), (16 + 8.5 * right, 7.5, "wrought iron")]):
                turns(f"pinion{side}{axis} {n}", axis, (across, y, 16) if axis == "z" else (16, y, across), -720)
                wheel(axis, (across, y), u, out, 8, 6, ramp)
    # on top: a large wheel drives two beside it, and the small one on its axle, a tier up, a fifth
    # an upright shaft's end, over and under, on an axle of its own
    turns("axle y", "y", (16, 16, 16), 360)
    for side, u, c in [("-", 0.1, 0), ("+", 28.9, 31)]:
        m.part(f"link{side}y", [4, 4, 4], parent="axle y")
        slab("y", (16, 16), u, 3, 6, 6, wood("gearbox end"), share="gearbox end")
        slab("y", (16, 16), c, 1, 9, 9, iron("gearbox collar"), share="gearbox collar")
    for name, c, u, length, teeth, ramp, thick, turn in [
        ("top 1", (12.5, 12.5), 25.8, 14, 12, "bronze", 3, 360),
        ("top 2", (20.5, 19.8), 25.9, 9, 8, "copper nugget", 3, -540),
        ("top 3", (22, 10), 26, 7, 6, "wrought iron", 3, -720),
        ("top 4", (12.5, 12.5), 29.2, 7, 6, "copper nugget", 2, 360),
        ("top 5", (9.5, 18.8), 29.1, 8, 6, "wrought iron", 2, -360),
    ]:
        turns(name, "y", (c[0], 16, c[1]), turn)
        wheel("y", c, u, 1, length, teeth, ramp, thick, hollow=length > 8)
    more = """
# working: the axles turn as the shafts joined to them do, every other wheel as its teeth are driven
[[clip]]
name = "turn"
length = 4.0
loop = true
key = [
""" + "\n".join(keys) + """
]

[[state]]
name = "working"
clip = "turn"
"""
    return m.write("copper", "an old copper frame with iron corners round dark works, solid toothed wheels on every side and on top, an iron socket a side for a shaft", more=more)


def portable_boiler():
    """A portable boiler a block and a half tall (ADR 0384), the wooden shaft running right through it along x: a stone
    firebox under it, behind the shaft an upright eight-sided bronze boiler with its chimney, and in front a cylinder
    whose rod pushes a yoke to and fro round the eccentric on the shaft, with a flywheel beside it."""
    m = Parts("portable boiler", w=256, turn=[0, -90, 0])
    bronze = lambda key: metal(key, ramp="bronze")
    iron = lambda key: metal(key, ramp="wrought iron")
    # the bed, and the firebox's door in its front
    m.box((1, 0, 1), (30, 8, 30), stone("firebox"))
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
        m.box((x - 0.25, 11.5, 11.5), (2, 9, 9), wood(("bearing block", k)))
    # the rod and its yoke, drawn at the stroke's middle, round the eccentric (radius 3.5, its middle 2.5 off the shaft's)
    m.part("rod", [4, 4, 4])
    m.box((19.25, 15.25, 7.75), (1, 1, 4), iron("rod"))
    for k, z in enumerate([11, 20]):
        m.box((19, 9, z), (2, 14, 1), iron(("cheek", k)))
    for k, y in enumerate([8.5, 22.5]):
        m.box((19.25, y, 11.25), (1, 1, 9), iron(("yoke end", k)))
    # the shaft itself, as `wooden_shaft` draws it, so a run of shafts goes on through
    m.part("shaft", [4, 4, 4])
    axle(m, "boiler shaft")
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


CASING = pc.Image.open(DATA / "textures" / "boiler casing.png").convert("RGB")


def casing(face, x, y, w, h):
    """The boiler casing's own texture on a piece made from one (ADR 0450): its 16 px a metre from the face's far corner, so a thinner
    side keeps the plate's edge where it meets the next casing."""
    return CASING.getpixel((x * 16 // 32, (y + 32 - h) * 16 // 32))


CASING_TONES = {"d": "boiler casing dark", "s": "boiler casing shade", "m": "boiler casing", "l": "boiler casing lit", "L": "boiler casing light"}


def hatch(face, x, y, w, h):
    """The frame every hatch of a machine has (ADR 0477), in the casing's own colours and the pipes' pixels of two: a bright rim, a dark
    groove, and a shaded field for what the hatch is."""
    i, j, n, k = x // 2, y // 2, w // 2, h // 2
    if min(w, h) < 4:
        return CASING_TONES["l" if face == "top" else "s"]
    ring = min(i, n - 1 - i, j, k - 1 - j)
    return CASING_TONES[("L" if j == 0 or i == 0 else "l") if ring == 0 else "d" if ring == 1 else "s"]


def hatches(m):
    """The frame on every face of a casing, flush but for a pixel."""
    m.box((0, 0, 0), (32, 32, 32), casing)
    faces(m, "hatch", 0.9, 28, lambda key: hatch, 0.1)


def interface(m, hot):
    """A machine's interface (ADR 0455), the one block of it that is its alone, its front toward -z, in a hatch's frame (ADR 0477): the
    machine's pressure on a dial, its lamps, a valve's wheel, and its fire's door, the coals behind it `hot` or cold. The lamps are red
    while it is only placed, green once it is a machine."""
    iron = lambda key: metal(key, ramp="wrought iron")
    cold = lambda face, x, y, w, h: pc.R("coal lump", 0.6 + pc.rnd("cold", x // 2, y // 2))
    m.box((0, 0, 0), (32, 32, 32), casing)
    m.box((2, 2, -1), (28, 28, 1), hatch)
    # the fire's door: a dark mouth, its bars, a bright lintel
    m.box((6, 5, -1.6), (20, 10, 1), embers("door") if hot else cold)
    m.box((5, 15, -2.4), (22, 2, 2), lambda face, x, y, w, h: CASING_TONES["L" if face == "top" or y == 0 else "m"])
    m.box((5, 4, -2.4), (22, 1, 2), lambda face, x, y, w, h: CASING_TONES["m"])
    for k in range(5):
        m.box((7.5 + 4 * k, 4.5, -2.2), (1, 10, 1), iron(("bar", k)), share="bar")
    # the dial, left; the screen with its lamps and the valve's wheel, right
    m.box((6, 18, -2), (9, 9, 1), lambda face, x, y, w, h: CASING_TONES["d"])
    m.box((6.5, 18.5, -2.6), (8, 8, 1), metal("dial", ramp="bronze"), sides={"-z": dial, "+z": dial})
    m.box((17, 18, -2), (9, 9, 1), lambda face, x, y, w, h: CASING_TONES["d"])
    for k in range(2):
        lit = hot == (k == 1)
        ramp, tone = (("glaze green", 5.5) if hot else ("ember", 4.4)) if lit else ("coal lump", 1.6)
        m.box((18, 19 + 4 * k, -2.5), (3, 3, 1), lambda face, x, y, w, h, ramp=ramp, tone=tone, lit=lit: pc.R(ramp, tone + (1.4 if lit and x == 0 and y == 0 else 0)))
    red = lambda face, x, y, w, h: pc.R("ember", 3.4)
    m.box((22.5, 19, -2.8), (2, 7, 1), red)
    m.box((21.5, 21.5, -3), (4, 2, 1), red)


def steel_boiler_interface():
    m = Parts("steel boiler interface")
    interface(m, False)
    return m.write("hematite", "a riveted steel block, a fire door, a dial, two lamps and a valve in the frame on its front")


def steel_boiler():
    """The formed boiler's heart (ADR 0450: a multiblock's pieces stay the blocks that were placed): its interface with the fire in, and a
    short chimney on the back of its top."""
    m = Parts("steel boiler", w=256)
    iron = lambda key: metal(key, ramp="wrought iron", base=3)
    none = lambda face, x, y, w, h: None
    interface(m, True)
    m.box((10, 97, 74), (12, 11, 12), iron("chimney"), sides={"bottom": none})
    m.box((8.5, 105, 72.5), (15, 4, 15), iron("chimney cap"))
    m.box((8.5, 96, 72.5), (15, 2, 15), iron("chimney foot"))
    more = """
# a fire door, over the chimney, and the top middle
[[point]]
name = "door"
part = "body"
at = [4, 2.5, -1]

[[point]]
name = "chimney"
part = "body"
at = [4, 28, 20]

[[point]]
name = "steam"
part = "body"
at = [4, 25, 12]

[[state]]
name = "lit"
effects = [{ effect = "smoke", point = "chimney" }]
sound = "boiler.run"
light = { point = "door", colour = "lamp", strength = 1.2 }

[[state]]
name = "turning"

[[state]]
name = "working"
effects = [{ effect = "smoke", point = "chimney" }, { effect = "steam", point = "steam" }]
sound = "boiler.run"
light = { point = "door", colour = "lamp", strength = 1.2 }
"""
    return m.write("hematite", "the interface, its fire in, and a chimney; the casings round it are blocks of their own", more=more)


def valve(m, y):
    """A safety valve standing at height `y` (the developer, 2026-12-16: the plain steel stack, not a copper valve with its lever): a foot
    plate, a short stack, and a cap that lifts while it blows off."""
    iron = lambda key: metal(("valve", key), ramp="wrought iron", base=3)
    m.box((5, y, 5), (22, 2, 22), iron("foot"))
    m.box((10, y + 2, 10), (12, 8, 12), iron("stack"))
    m.part("lever", [2.5, (y + 10) / 4, 4])
    m.box((9, y + 10, 9), (14, 4, 14), iron("cap"))


# what blows off when the pressure is up: played from its cell by the boiler's heat (client frame.rs)
BLOWS = """
[[point]]
name = "steam"
part = "body"
at = [4, %s, 4]

[[state]]
name = "working"
effects = [{ effect = "%s", point = "steam" }]
sound = "%s"
"""

BLOWS_VALVE = """
[[point]]
name = "steam"
part = "body"
at = [4, %s, 4]

[[clip]]
name = "lift"
length = 1.0
loop = true
key = [
  { part = "lever", t = 0.0, turn = [0, 0, 0] },
  { part = "lever", t = 0.5, turn = [0, 0, 8] },
  { part = "lever", t = 1.0, turn = [0, 0, 0] },
]

[[state]]
name = "working"
clip = "lift"
effects = [{ effect = "%s", point = "steam" }]
sound = "%s"
"""


def louvres(m):
    """The slots a safety valve lets its steam out by: four across the hatch's field."""
    def slots(face, x, y, w, h):
        k = y % 5
        return pc.R("coal lump", 0.6) if k in (1, 2) else CASING_TONES["L" if k == 3 else "m"]
    faces(m, "louvres", 1.5, 19, lambda key: slots, 0.5)


def safety_valve():
    """A boiler casing with the valve on top of it."""
    m = Parts("safety valve")
    hatches(m)
    louvres(m)
    valve(m, 33)
    # (it blows off as the boiler's does when a pipe beside it lets steam out through it, ADR 0445)
    return m.write("hematite", "a riveted steel block with a weighted bronze safety valve on it", more=BLOWS_VALVE % (11, "steam blast", "steam.valve"))


def boiler_valve():
    """Formed, the safety valve as it was placed (ADR 0450)."""
    m = Parts("boiler valve")
    hatches(m)
    louvres(m)
    valve(m, 33)
    return m.write("hematite", "a riveted steel block with a weighted bronze safety valve on it", more=BLOWS_VALVE % (11, "steam blast", "steam.valve"))


def boiler_wall():
    """Nothing to see: a formed casing is a cube of its own (ADR 0450). With no valve the top one whistles by this model's state."""
    m = Parts("boiler wall")
    m.box((15, 15, 15), (1, 1, 1), lambda face, x, y, w, h: None)
    return m.write("hematite", "nothing, the casing is a cube; its steam and whistle", more=BLOWS % (8.2, "steam leak", "steam.whistle"))


# The steel boiler's parts (ADR 0452: one goes in any casing's place): a casing with what it does standing out of every face, so it needs no
# turn; what stands out into the casings beside it is hidden in them. Placed and formed look alike (ADR 0450).
def faces(m, name, out, size, paint, sink=0, sides=None):
    """A plate `size` px square on each face of the cube, standing `out` px out of it and `sink` px in it (two on one face sink apart)."""
    lo = 16 - size / 2
    for axis in range(3):
        for n, u in enumerate([-out, 32 - sink]):
            at, wide = [lo] * 3, [size] * 3
            at[axis], wide[axis] = u, int(out + sink)
            m.box(tuple(at), tuple(wide), paint((name, axis, n)), share=f"{name} {axis} {n}" if sides else f"{name} {axis}", sides=sides((axis, n)) if sides else None)


def face_name(axis, n):
    return (("-x", "+x"), ("bottom", "top"), ("-z", "+z"))[axis][n]


def intake(name):
    """A large bolted copper flange on every face, with a dark bore, where a pipe joins it (ADR 0430)."""
    m = Parts(name)
    m.box((0, 0, 0), (32, 32, 32), casing)
    faces(m, "hatch", 0.9, 28, lambda key: hatch, 0.1)
    sockets(m, ["+x", "-x", "+y", "-y", "+z", "-z"], 2, lo=2)
    return m.write("hematite", "a riveted steel block with a big copper pipe flange in a frame on each face")


def boiler_intake():
    return intake("boiler intake") + intake("boiler inlet")


def ends_of(axis, at, size):
    """The two boxes of a pair on the faces across `axis`, given for the near one (its x from the face's plane outward)."""
    near, far = (-at[0] - size[0], at[1], at[2]), (32 + at[0], at[1], at[2])
    return [along(axis, at_, size) for at_ in (near, far)]


def generator():
    """A dynamo's end in the frame on every face (the developer's reference, 2026-12-16): a coil of copper wire round a dark mouth, and a
    steel fan turning in it."""
    files = []
    for name in ["generator", "boiler generator"]:
        m = Parts(name, w=256)

        def mouth(face, x, y, w, h):
            r = math.hypot(x - (w - 1) / 2, y - (h - 1) / 2)
            if min(w, h) < 4 or r > 11.2:
                return CASING_TONES["s"]
            return pc.R("coal lump", 0.8) if r < 8.6 else pc.R("copper nugget", 5.4 if int(math.atan2(y - (h - 1) / 2, x - (w - 1) / 2) * 5.1 + 40) % 2 else 2.8)
        hatches(m)
        faces(m, "mouth", 1.5, 22, lambda key: mouth, 0.5)
        keys = []
        for axis in "xyz":
            m.part(f"fan {axis}", [4, 4, 4])
            for k in range(4):
                turn = tuple(45 * k if a == axis else 0 for a in "xyz")
                for at, size in ends_of(axis, (1.6 + 0.03 * k, 8, 14.5), (1, 16, 3)):
                    m.box(at, size, lambda face, x, y, w, h: tone("wrought iron", 5.4 if (y if h < w else x) == 0 else 4.2), turn, share=f"fan {axis}")
            for at, size in ends_of(axis, (2, 13.5, 13.5), (1, 5, 5)):
                m.box(at, size, metal("fan hub", ramp="bronze"), share=f"fan hub {axis}")
            keys += about(axis, f"fan {axis}", 4.0)
        files += m.write("hematite", "a riveted steel block, a coil of copper wire and a steel fan in the frame on each face", more=working(keys, 4.0))
    return files


def shaft_outlet():
    """A bronze bearing in the frame on every face, the shaft's round end in it; formed, they turn with the boiler's shaft (ADR 0452)."""
    files = []
    for name in ["shaft outlet", "boiler outlet"]:
        m = Parts(name, w=256)

        def bearing(face, x, y, w, h):
            i, j, n = x // 2, y // 2, w // 2
            if min(w, h) < 4:
                return pc.R("bronze", 3)
            ring, corner = min(i, n - 1 - i, j, n - 1 - j), min(i, n - 1 - i) == min(j, n - 1 - j)
            if ring == 0:
                return pc.R("bronze", 5 if j == 0 or i == 0 else 3)
            return pc.R("coal lump", 1.4) if ring == 1 and corner else pc.R("bronze", 4.2) if ring == 1 else pc.R("bronze", 1.6) if ring == 2 else pc.R("coal lump", 0.6)
        hatches(m)
        faces(m, "bearing", 2, 20, lambda key: bearing)
        keys = []
        for axis in "xyz":
            m.part(f"axle {axis}", [4, 4, 4])
            for k, (a, b) in enumerate([(7, 3), (3, 7), (7, 3), (3, 7)]):
                turn = tuple(45 * (k // 2) if q == axis else 0 for q in "xyz")
                for at, size in ends_of(axis, (0.01 * k, 16 - a / 2, 16 - b / 2), (3, a, b)):
                    m.box(at, size, lambda face, x, y, w, h: pc.R("bench wood", 4.4 if min(w, h) == 3 and max(w, h) == 7 else 3.2), turn, share=f"outlet stave {axis} {a}")
            for at, size in ends_of(axis, (3.04, 14.5, 14.5), (1, 3, 3)):
                m.box(at, size, metal("outlet key", ramp="steel"), share=f"outlet key {axis}")
            keys += about(axis, f"axle {axis}", 4.0)
        files += m.write("hematite", "a riveted steel block with a bronze bearing and the shaft's end in the frame on each face", more=working(keys, 4.0) if name == "boiler outlet" else "")
    return files


def pump(electric=False):
    """A pump (the developer's picture, 2026-12-16; ADR 0476): on a dark bed a copper body in bronze trim with two vents on top, and before
    it a grey head open in front, the shaft's wheel turning in it. A dark port on the sides where pipes join. The electric pump ([draft]):
    the same with a riveted motor box on the head's lid and a cable gland, and no shaft's ends."""
    m = Parts("electric pump" if electric else "pump", w=256, turn=[0, -90, 0])
    copper = {"D": "pipe copper dark", "S": "pipe copper shade", "M": "pipe copper", "L": "pipe copper lit", "H": "pipe copper light"}
    noise = lambda key, face, i, j: pc.rnd("pump", key, face, i, j)

    # (every painting in the pipes' pixels of two)
    def grey(key, lift=0.0):
        def p(face, x, y, w, h):
            i, j, n, k = x // 2, y // 2, (w + 1) // 2, (h + 1) // 2
            t = 3.4 + lift + 0.8 * (noise(key, face, i, j) - 0.5) + {"top": 1.0, "bottom": -1.2}.get(face, 0.0)
            return tone("wrought iron", t + (0.9 if j == 0 else -0.9 if j == k - 1 else 0.0))
        return p

    def bed(face, x, y, w, h):
        i, j = x // 2, y // 2
        edge = min(i, w // 2 - 1 - i, j, (h + 1) // 2 - 1 - j) == 0
        if face == "bottom" and max(abs(x - 15.5), abs(y - 15.5)) < 6:
            return pc.R("coal lump", 0)
        return pc.R("coal lump", 2.0 + (0.9 if edge else 0.0) + 0.9 * (noise("bed", face, i, j) - 0.5))

    def body(face, x, y, w, h):
        i, j, n, k = x // 2, y // 2, w // 2, (h + 1) // 2
        ring = min(i, n - 1 - i, j, k - 1 - j)
        corner = min(i, n - 1 - i) <= 1 and min(j, k - 1 - j) <= 1
        if face == "top":
            if ring == 0:
                return copper["S" if corner else "L" if noise("top", face, i, j) > 0.3 else "M"]
            for a in (2, 7):
                u, v = min(i - 2, 6 - i), min(j - a, a + 3 - j)
                if u >= 0 and v >= 0:
                    return pc.R("coal lump", 1.0 if u and v else 2.6)
            return pc.R("bronze", 5) if ring == 1 else copper["M"]
        if ring == 0:
            return copper["D" if j == k - 1 else "H" if j == 0 else "M"]
        if corner or ring == 1 and i in (1, n - 2):
            return pc.R("bronze", 5 if j < k // 2 else 4)
        return copper["S" if j in (1, k - 2) or j % 4 == 1 else "D"]

    def plate(face, x, y, w, h):
        i, j = x // 2, y // 2
        if w < 14 or h < 14:
            return tone("wrought iron", 2)
        if 2 <= i <= 4 and 2 <= j <= 4:
            return tone("wrought iron", 5 if j == 2 else 2)
        return tone("wrought iron", 4.4 if min(i, j) == 0 else 2.4 if max(i, j) == 6 else 3.4)

    def port(face, x, y, w, h):
        i, j = x // 2, y // 2
        if w < 14 or h < 14:
            return tone("wrought iron", 4 if face == "top" else 2.4)
        ring = min(i, 6 - i, j, 6 - j)
        return tone("wrought iron", 4) if ring == 0 else tone("wrought iron", 1.4) if ring == 1 else pc.R("coal lump", 0)

    def lid(face, x, y, w, h):
        # (cooling slots across it)
        if face == "top" and x // 2 in (1, 3, 5) and 2 <= y // 2 <= h // 2 - 3:
            return tone("wrought iron", 1.6)
        return grey("lid", 0.5)(face, x, y, w, h)

    m.box((0, 0, 0), (32, 5, 32), bed)
    m.box((13, 5, 3), (18, 27, 26), body)
    m.box((30.5, 9, 9), (1, 14, 14), plate)
    m.box((1, 24, 5), (13, 3, 22), lid)
    for z, wall, post in ((5, 5.5, 1), (24, 25.5, 27)):
        m.box((1, 5, z), (3, 19, 3), grey("pillar"), share="pump pillar")
        m.box((3.3, 4.4, wall), (11, 20, 1), grey("wall", -1.2), share="pump wall")
        m.box((3, 5, post), (4, 14, 4), grey("post", 0.4), share="pump post")
    for z in (0, 26):
        m.box((9, 9, z), (14, 14, 6), port, share="pump port")
    if electric:
        m.box((1.5, 27, 6), (12, 8, 20), hatch)
        m.box((5, 30, 25.5), (5, 3, 3), metal("pump gland", ramp="bronze"))
    m.part("shaft", [4, 4, 4])
    # (inside the head; where a shaft joins in front, its end comes out in a bronze collar)
    axle(m, "pump shaft", 3, 28)
    for a in (0, 45, 90, 135):
        m.box((5, 14, 8), (4, 4, 16), metal("pump wheel", ramp="bronze"), (a, 0, 0), share="pump wheel")
    if electric:
        more = working(about("x", "shaft"), more='sound = "pump.chug"\n').replace("its shaft does", "it has work and power by wire")
        return m.write("copper", "the pump with a riveted motor box on its head's lid and a cable gland", more=more)
    for part, x in (("link-z", 0), ("link+z", 28)):
        m.part(part, [4, 4, 4], "shaft")
        coupling(m, 0 if x == 0 else 31, "pump coupling")
        for a in (0, 45):
            m.box((x + (0.3 if a else 0.5), 10.5, 10.5), (3, 11, 11), metal("pump collar", ramp="bronze"), (a, 0, 0), share="pump collar")
    return m.write("copper", "a copper body in bronze trim on a dark bed, a grey head open in front, a bronze wheel turning in it", more=working(about("x", "shaft"), more='sound = "pump.chug"\n'))


def pump_intake():
    """The offshore pump's intake ([draft] offshore pump), the cell over the water one on from the pump: a riveted casing arm out of the
    pump (its z 0), and at its end a copper hose hanging a metre down into the water to a strainer (a model may leave its block)."""
    m = Parts("pump intake", w=256)
    iron = lambda key: metal(("intake", key), ramp="wrought iron")
    copper = lambda key: metal(("intake", key), ramp="copper nugget")

    def strainer(face, x, y, w, h):
        # (holes in rows, a lit rim)
        i, j = x // 2, y // 2
        if min(i, j, w // 2 - 1 - i, (h + 1) // 2 - 1 - j) == 0:
            return tone("wrought iron", 4.4)
        return pc.R("coal lump", 0) if (i + j) % 2 else tone("wrought iron", 2.6)

    m.box((7, 17, 0), (18, 12, 22), hatch)
    m.box((5, 14, 18), (22, 17, 12), hatch)
    m.box((9, 11, 2), (14, 6, 4), iron("bracket"))
    m.box((12, -30, 20), (8, 44, 8), copper("hose"))
    for k, y in enumerate((8, -12)):
        m.box((10.5, y, 18.5), (11, 3, 11), iron(("flange", k)), share="intake flange")
    m.box((9, -36, 17), (14, 7, 14), strainer)
    return m.write("copper", "a riveted casing arm out of the pump and a copper hose hanging a metre down to a strainer")


def about(axis, part, secs=4.0, turn=360):
    """The keys of `part` turning evenly `turn` degrees about `axis` in a clip `secs` long."""
    end = ", ".join(str(turn if a == axis else 0) for a in "xyz")
    return [f'  {{ part = "{part}", t = 0.0, turn = [0, 0, 0] }},', f'  {{ part = "{part}", t = {secs}, turn = [{end}] }},']


def working(keys, secs=4.0, more=""):
    """A clip of `keys` and the state that plays it while the shaft turns."""
    return f"""
# working: it turns while its shaft does (the server's `ToClient::Turning`)
[[clip]]
name = "turn"
length = {secs}
loop = true
key = [
""" + "\n".join(keys) + f"""
]

[[state]]
name = "working"
clip = "turn"
{more}"""


def axle(m, key, x=0, long=32):
    """A length of the wooden shaft along x: a true octagon 7 px across, of four slabs a side wide (two crossed squares are a star)."""

    def grain(face, px, y, w, h):
        # (a stave's worn middle between darker edges, the same on every side since it turns; its cut end dark)
        if face in ("+x", "-x"):
            return pc.R("bench wood", 2.4)
        edge = min(px, y) if w < h else y
        return pc.R("bench wood", (4.6 if edge == 1 else 3.4) + 1.4 * (pc.rnd(key, face, (y if w < h else px) // 4, edge) - 0.5))
    for k, (size, turn) in enumerate([((7, 3), 0), ((3, 7), 0), ((7, 3), 45), ((3, 7), 45)]):
        # (the sides a hair off what is on the axle: two on one plane flicker; the ends are one colour, and stay in the cell)
        m.box((x + 0.002 * k, 16.03 - size[0] / 2, 15.97 - size[1] / 2), (long, *size), grain, (turn, 0, 0), share=f"{key} stave {size[0]}")


def ends(m, key, parent="shaft"):
    """The couplings at both ends of an axle."""
    for side, x in [("-z", 0), ("+z", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent=parent)
        coupling(m, x, (key, side))


def flywheel():
    """A cast iron wheel 1.7 m across on the shaft, its foot in a slot in the ground, between two bearings on pedestals."""
    m = Parts("flywheel", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(("flywheel", key), ramp="wrought iron")
    for k, x in enumerate([2, 26]):
        m.box((x, 0, 10), (4, 11, 12), pc.stones(("flywheel pedestal", k)))
        m.box((x - 0.3, 10.5, 11.5), (5, 9, 9), metal(("flywheel bearing", k), ramp="bronze"))
    m.part("shaft", [4, 4, 4])
    axle(m, "flywheel axle")
    m.box((11, 11, 11), (10, 10, 10), iron("hub"))
    m.box((11.3, 11, 11), (9, 10, 10), iron("hub corners"), (45, 0, 0))
    for k in range(6):
        about_x(m, (4, 3, 18), 13, 60 * k, iron("spoke"), 14, share="flywheel spoke")
    for k in range(12):
        about_x(m, (8, 5, 14), 24.2, 30 * k, iron("rim"), 12, radial=False, share="flywheel rim")
    for k in range(6):
        about_x(m, (9, 2, 3), 27.4, 60 * k + 30, metal("flywheel bolt", ramp="bronze"), 11.5, radial=False, share="flywheel bolt")
    ends(m, "flywheel coupling")
    return m.write("hematite", "a cast iron flywheel on the shaft between two bearings", more=working(about("x", "shaft")))


def clutch(shut):
    """Two toothed iron jaws on the shaft and the lever that slides one into the other: in, or (`shut` False) apart."""
    m = Parts("clutch" if shut else "open clutch", turn=[0, -90, 0])
    iron = lambda key: metal(("clutch", key), ramp="wrought iron")
    bronze = lambda key: metal(("clutch", key), ramp="bronze")
    m.box((2, 0, 5), (28, 3, 22), wood("clutch bed"))
    for k, x in enumerate([3, 26]):
        m.box((x, 3, 11.5), (3, 8, 9), wood(("clutch post", k)))
        m.box((x - 0.3, 10.5, 11), (4, 10, 10), iron(("bearing", k)))
    # the lever on the bed's front, a fork at its foot round the sliding jaw, a red knob on top
    tilt = -14 if shut else 18
    m.box((15, 3, 3), (4, 5, 3), iron("lever foot"))
    m.box((16, 5, 4), (2, 27, 2), iron("lever"), (0, 0, tilt))
    knob = 16 + (-1 if tilt > 0 else 1) * 27 * math.sin(math.radians(abs(tilt))) * 0.5
    m.box((knob - 1 + (-3.5 if tilt > 0 else 3), 30, 3), (4, 4, 4), lambda face, x, y, w, h: pc.R("ember", 2.2 + 0.8 * pc.rnd("knob", face, x, y)))
    m.part("shaft", [4, 4, 4])
    if shut:
        axle(m, "clutch axle")
    else:
        axle(m, "clutch axle", 0, 13)
        axle(m, "clutch axle b", 19, 13)
    apart = 0 if shut else 2.5
    m.box((9.5 - apart * 0.4, 8, 8), (5, 16, 16), iron("fixed jaw"))
    m.box((9.8 - apart * 0.4, 8, 8), (4, 16, 16), iron("fixed jaw corners"), (45, 0, 0))
    m.box((17 + apart, 8.5, 8.5), (5, 15, 15), bronze("sliding jaw"))
    m.box((17.3 + apart, 8.5, 8.5), (4, 15, 15), bronze("sliding jaw corners"), (45, 0, 0))
    for k in range(4):
        about_x(m, (3, 4, 4), 6, 90 * k + 45, iron("tooth"), 14 - apart * 0.4, share="clutch tooth")
        about_x(m, (3, 4, 4), 5.8, 90 * k, bronze("tooth b"), 14.3 + apart, share="clutch tooth b")
    if shut:
        ends(m, "clutch coupling")
    return m.write("log", "a jaw clutch on the shaft and its lever, " + ("joined" if shut else "apart"), more=working(about("x", "shaft")) if shut else "")


def upright_shaft():
    """The wooden shaft standing up, in an iron bracket."""
    m = Parts("upright shaft")
    m.part("shaft", [4, 4, 4])
    m.box((13, 0, 13), (6, 32, 6), wood("upright axle"))
    m.box((13, 0.5, 13), (6, 31, 6), wood("upright axle corners"), (0, 45, 0))
    for k, y in enumerate([1, 28]):
        m.box((12, y, 12), (8, 3, 8), metal(("upright collar", k), ramp="wrought iron"))
    for side, y in [("-y", 0), ("+y", 31)]:
        m.part(f"link{side}", [4, 4, 4], parent="shaft")
        m.box((11.5, y, 11.5), (9, 1, 9), metal(("upright coupling", side), ramp="wrought iron"))
    return m.write("log", "an octagonal oak axle standing up, iron collars and couplings", more=working(about("y", "shaft")))


def toothed(m, key, ramp, x, y, length, teeth, thick=4):
    """A toothed wheel about the line along x at height `y` (z 16): a bar a pair of teeth and two discs over them."""
    for k in range(teeth // 2):
        m.box((x + 0.05 * k, y - length / 2, 14.5), (thick, length, 3), flat(ramp, 3.4), (180 * k / (teeth // 2), 0, 0), f"{key} tooth")
    size = round(length * 0.66)
    for k in range(3):
        m.box((x - 0.5 - 0.07 * k, y - size / 2, 16 - size / 2), (thick + 1, size, size), rim(size, ramp, length > 14), (30 * k, 0, 0), f"{key} disc")


def step_gear():
    """Two to one: a large wheel on the slow end's axle drives a small one on a lay shaft over it, whose other wheel drives its like on the
    fast end's axle; in an open iron frame, an arrow of bronze on top toward the fast end."""
    m = Parts("step gear", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(("step gear", key), ramp="wrought iron")
    m.box((1, 0, 4), (30, 2, 24), iron("bed"))
    for k, x in enumerate([1, 14.5, 28]):
        for n, z in enumerate([4, 25]):
            m.box((x, 2, z), (3, 32, 3), aged, share="step gear post")
        m.box((x + 0.2, 12.5, 7), (2, 7, 18), aged, share="step gear beam")
        m.box((x + 0.1, 27.5, 7), (2, 5, 18), aged, share="step gear top beam")
    for n, z in enumerate([4.2, 25.2]):
        m.box((4, 31, z), (25, 2, 2), aged, share="step gear rail")
    m.box((9, 33, 15), (12, 1, 2), metal("arrow", ramp="bronze"))
    m.box((19.1, 33.1, 13), (2, 1, 6), metal("arrow head", ramp="bronze"))
    m.box((21, 33.2, 14.5), (2, 1, 3), metal("arrow tip", ramp="bronze"))
    m.part("slow", [4, 4, 4])
    axle(m, "slow axle", 0, 15)
    toothed(m, "slow wheel", "bronze", 7, 16, 21, 16)
    m.part("lay", [4, 30 / 4, 4])
    m.box((3, 28, 14), (26, 4, 4), iron("lay shaft"))
    toothed(m, "lay pinion", "copper nugget", 7.1, 30, 10, 8)
    toothed(m, "lay wheel", "wrought iron", 21, 30, 15, 12)
    m.part("fast", [4, 4, 4])
    axle(m, "fast axle", 17, 15)
    toothed(m, "fast wheel", "bronze", 21.1, 16, 15, 12)
    for side, x, parent in [("-z", 0, "slow"), ("+z", 31, "fast")]:
        m.part(f"link{side}", [4, 4, 4], parent=parent)
        coupling(m, x, ("step coupling", side))
    return m.write("copper", "toothed wheels on two axles and a lay shaft over them, in an iron frame", more=working(about("x", "slow") + about("x", "lay", turn=-720) + about("x", "fast", turn=720)))


def conveyor():
    """A belt a block high and a block long, running to +x: a leather belt with oak slats between two copper rails, a roller at each end, on iron legs."""
    m = Parts("conveyor", w=256, turn=[0, -90, 0])
    belt = lambda face, x, y, w, h: pc.R("hide leather", 2.6 + 0.8 * pc.rnd("belt", face, x // 2, y // 2) - (0.8 if min(y, h - 1 - y) == 0 else 0))
    m.box((0, 28, 4), (32, 3, 24), belt)
    m.box((0, 21, 4.2), (32, 2, 23), belt)
    for k, z in enumerate([1, 28]):
        m.box((0, 22, z), (32, 10, 3), aged, share="conveyor rail")
        for n, x in enumerate([3, 25]):
            m.box((x, 0, z + 0.3), (4, 22, 2), metal("conveyor leg", ramp="wrought iron"), share="conveyor leg")
            m.box((x - 0.5, -0.1, z - 0.2), (5, 2, 3), metal("conveyor foot", ramp="wrought iron"), share="conveyor foot")
    m.box((13, 8, 4), (6, 3, 24), wood("conveyor stretcher"))
    for k, x in enumerate([4, 28]):
        m.part(f"roller {k}", [x / 4, 26 / 4, 4])
        m.box((x - 2.5, 23.5, 4.3), (5, 5, 23), wood(("roller", k)), share="conveyor roller")
        m.box((x - 2, 24, 0.4), (4, 4, 1), metal("roller end", ramp="bronze"), share="conveyor roller end")
        m.box((x - 2, 24, 30.6), (4, 4, 1), metal("roller end", ramp="bronze"), share="conveyor roller end")
    m.part("slats", [4, 4, 4])
    for k in range(4):
        m.box((8 * k, 30.6, 4.5), (2, 1, 23), wood(("slat", k)), share="conveyor slat")
    keys = [f'  {{ part = "slats", t = 0.0, move = [0, 0, 0] }},', f'  {{ part = "slats", t = 0.25, move = [2, 0, 0] }},']
    # (a square roller a quarter turn looks as it did; its belt goes 8 px meanwhile)
    return m.write("log", "a leather belt with oak slats over two rollers between copper rails", more=working(keys + about("z", "roller 0", 0.25, -90) + about("z", "roller 1", 0.25, -90), 0.25))


def prospecting_drill():
    """A drilling derrick over the 2 x 2 blocks at its own cell's i and j sides (ADR 0475), 4.5 tall: four oak legs leaning together, braced, a crown
    wheel on top; in its own cell the shaft, whose pinion turns a toothed table round the square drill rod in the derrick's middle."""
    m = Parts("prospecting drill", w=512, turn=[0, -90, 0])
    iron = lambda key: metal(("drill", key), ramp="wrought iron")
    bronze = lambda key: metal(("drill", key), ramp="bronze")
    cx, cz, top, foot = 32, 0, 138, 26  # (the 2 x 2's middle, before the body's quarter turn)
    long = round(math.hypot(top, math.hypot(foot - 7, foot - 7)))
    # a leg: a box along y about its middle, leaned along the diagonal (turned about y, then leaned about its own z)
    for k, (sx, sz) in enumerate([(-1, -1), (1, -1), (1, 1), (-1, 1)]):
        for part in range(3):
            mid = (2 * part + 1) / 6
            r = foot + (7 - foot) * mid
            t = math.degrees(math.atan2(foot - 7, top))
            m.box((cx + sx * r - 3, top * mid - long / 6, cz + sz * r - 3), (6, long // 3 + 1, 6), wood(("leg", k, part)), (-sz * t, 0, sx * t), share=f"drill leg {part}")
        m.box((cx + sx * foot - 5, 0, cz + sz * foot - 5), (10, 3, 10), iron("shoe"), share="drill shoe")
    # three rings of braces
    for n, y in enumerate([44, 76, 108]):
        r = foot + (7 - foot) * y / top
        for s in [-1, 1]:
            m.box((cx - r, y - 2, cz + s * r - 1.5), (round(2 * r), 4, 3), wood(("brace x", n)), share=f"drill brace x {n}")
            m.box((cx + s * r - 1.5, y - 2.2, cz - r), (3, 4, round(2 * r)), wood(("brace z", n)), share=f"drill brace z {n}")
    m.box((cx - 10, top - 4, cz - 10), (20, 5, 20), iron("crown"))
    for x in [-5, 2.5]:
        m.box((cx + x, top + 1, cz - 3), (3, 12, 6), aged, share="drill crown post")
    # the table: an iron frame between the legs' feet, the shaft's bearings in its own cell
    for k, s in enumerate([-1, 1]):
        m.box((cx - 26, 3, cz + s * 22 - 3), (52, 5, 6), iron(("sill x", k)), share="drill sill x")
        m.box((cx + s * 22 - 3, 3.2, cz - 20), (6, 5, 40), iron(("sill z", k)), share="drill sill z")
    m.box((cx - 9, 3.4, cz - 20), (18, 4, 40), iron("table"))
    for k, x in enumerate([2.2, 20]):
        m.box((x, 0, 11.5), (3, 11, 9), iron(("bearing", k)))
        m.box((x - 0.3, 10.5, 11), (4, 10, 10), bronze(("bearing block", k)))
    m.part("shaft", [4, 4, 4])
    axle(m, "drill axle", 0, 30)
    for k in range(4):
        m.box((25 + 0.05 * k, 9, 14.5), (4, 14, 3), flat("bronze", 3.4), (45 * k, 0, 0), "drill pinion")
    ends(m, "drill coupling")
    m.part("rod", [cx / 4, 4, cz / 4])
    for k in range(6):
        m.box((cx - 15, 24 + 0.05 * k, cz - 1.5), (30, 3, 3), flat("bronze", 3.8), (0, 30 * k, 0), "drill crown wheel")
    for k in range(2):
        m.box((cx - 6, 23.4 + 0.1 * k, cz - 6), (12, 5, 12), iron("rod clamp"), (0, 45 * k, 0), "drill clamp")
    for k in range(5):
        m.box((cx - 2, 28 * k - 2 + 0.02 * k, cz - 2), (4, 28, 4), metal("drill rod", ramp="steel"), share="drill rod")
    m.part("crown wheel", [cx / 4, (top + 9) / 4, cz / 4])
    for k in range(4):
        m.box((cx - 1.4 + 0.05 * k, top, cz - 1.5), (3, 18, 3), flat("wrought iron", 3.6), (45 * k, 0, 0), "drill pulley")
    more = working(about("x", "shaft") + about("y", "rod") + about("x", "crown wheel"), more='sound = "digger"\n')
    return m.write("log", "a drilling derrick of four leaning oak legs over 2 x 2 blocks, an iron table of toothed wheels turning a steel rod in its middle", more=more)


def sleeper(key):
    return wood(("sleeper", key))


def railhead(face, x, y, w, h):
    """Iron rail: worn bright on top, rusty brown at its foot."""
    if face == "top":
        return tone("steel", 5.0 + pc.rnd("railhead", x, y))
    return tone("wrought iron", 4.0 - 1.4 * y / max(1, h - 1) + 0.8 * pc.rnd("rail side", face, x, y))


def straight(m):
    """Four sleepers and two rails along z, 18 px apart."""
    for k in range(4):
        m.box((3, 0, 2 + 8 * k), (26, 2, 4), sleeper(k))
    for x in (6, 24):
        m.box((x, 2, 0), (2, 3, 32), railhead, share="rail")


def rail():
    m = Parts("rail", w=256)
    straight(m)
    return m.write("hematite", "two iron rails on four sleepers")


def rail_curve():
    """A quarter turn from its +z side to its +x side, about the corner between them."""
    m = Parts("rail curve", w=256)
    for k in range(4):
        a = 11.25 + 22.5 * k
        c, s = math.cos(math.radians(a)), math.sin(math.radians(a))
        m.box((32 - 16 * c - 13, 0.01 * k, 32 - 16 * s - 2), (26 if k in (0, 3) else 24, 2, 4), sleeper(("curve", k)), (0, -a, 0))
    for r, n in ((7, 4), (25, 8)):
        long = round(2 * (r + 1) * math.tan(math.radians(45 / n)) + 0.5)
        for k in range(n):
            a = 90 / n * (k + 0.5)
            c, s = math.cos(math.radians(a)), math.sin(math.radians(a))
            m.box((32 - r * c - 1, 2 + 0.02 * (k % 2), 32 - r * s - long / 2), (2, 3, long), railhead, (0, -a, 0), f"curve rail {r}")
    return m.write("hematite", "two iron rails bent round a corner on four sleepers")


def rail_slope():
    """Up from its -z side at the floor to its +z side a block higher, on a trestle."""
    m = Parts("rail slope", w=256)
    r = math.sqrt(0.5)

    def lean(x, along, up, size, paint, share=None):
        # `along` px from the slope's middle, its foot `up` px off it
        d = up + size[1] / 2
        m.box((x, 16 + along * r + d * r - size[1] / 2, 16 + along * r - d * r - size[2] / 2), size, paint, (-45, 0, 0), share)

    for k in range(5):
        lean(3, -18 + 9 * k, 0, (26, 2, 4), sleeper(("slope", k)))
    for x in (6, 24):
        lean(x, 0, 2, (2, 3, 46), railhead, "slope rail")
    for x in (5, 23):
        m.box((x, 0, 27), (4, 26, 4), wood(("trestle", x)))
        m.box((x + 0.2, 0, 14), (4, 13, 4), wood(("trestle short", x)))
    m.box((4, 10, 27.5), (24, 3, 3), wood("trestle beam"))
    return m.write("hematite", "two iron rails up a wooden trestle")


def driven_rail():
    """A rail with a bronze chain wheel at each end and a toothed belt between them, its dogs pointing to +z; on a side where a shaft joins, an iron
    standard with the shaft's bearing."""
    m = Parts("driven rail", w=256, turn=None)
    straight(m)
    m.box((10, 1.5, 1), (12, 2, 30), metal("driven bed", ramp="wrought iron"))
    for k, z in enumerate((5, 27)):
        m.part(f"roller {k}", [4, 1, z / 4])
        m.box((8, 2.5, z - 2), (16, 3, 3), metal("drive roller", ramp="bronze"), share="drive roller")
    m.part("dogs", [4, 4, 4])
    for k in range(4):
        for side, x in ((1, 11.4), (-1, 15.6)):
            m.box((x, 3.6, 8 * k + 2.5), (5, 2, 2), metal("dog", ramp="copper nugget"), (0, -35 * side, 0), "dog")
    for side, x in (("-x", 0), ("+x", 28)):
        m.part(f"link{side}", [4, 4, 4])
        m.box((x, 0, 12), (4, 20, 8), metal("drive standard", ramp="wrought iron"), share="drive standard")
        m.box((x - 1 if x else x + 3.2, 13, 13), (2, 6, 6), metal("drive bearing", ramp="bronze"), share="drive bearing")
    keys = ['  { part = "dogs", t = 0.0, move = [0, 0, 0] },', '  { part = "dogs", t = 0.25, move = [0, 0, 2] },']
    return m.write("copper", "iron rails with bronze rollers and a belt of copper dogs between them", more=working(keys + about("x", "roller 0", 0.25, 90) + about("x", "roller 1", 0.25, 90), 0.25))


def tub(ramp, tone):
    """A wall of riveted plate: a bright rim, rivets under it and along the foot, rust in the corners."""
    def p(face, x, y, w, h):
        n = 0.8 * pc.rnd("tub", ramp, face, x, y)
        if face == "top":
            return pc.R(ramp, 6 + n)
        if y in (2, h - 3) and x % 4 == 2:
            return pc.R(ramp, tone + 2.4)
        if pc.rnd("rust", face, x // 2, y // 2) > 0.9 - 0.15 * y / h:
            return pc.R("copper nugget", 1.4 + n)
        return pc.R(ramp, tone + n - 1.2 * y / h)
    return p


def undercarriage(m):
    """The cart's frame with a buffer at each end, and two axles of flanged wheels, 8 px across, that stand on the rails (5 px up)."""
    for x in (9, 20):
        m.box((x, 10, 2), (3, 3, 28), wood(("cart sill", x)), share="cart sill")
    for z in (0, 30):
        m.box((7, 9.5, z), (18, 4, 2), metal("buffer", ramp="wrought iron"), share="buffer")
    for k, z in enumerate((8, 24)):
        m.part(f"axle {k}", [4, 9 / 4, z / 4])
        m.box((6, 8, z - 1), (20, 2, 2), metal("cart axle", ramp="steel"), share="cart axle")
        for x in (5.5, 24.5):
            for t in (0, 45):
                m.box((x, 5, z - 4), (2, 8, 8), rim(8, "wrought iron", True), (t, 0, 0), "cart wheel")


ROLL = """
# roll: its wheels once round; the client plays it by the way the cart went
[[clip]]
name = "roll"
length = 1.0
loop = true
key = [
"""


def rolls():
    return ROLL + "\n".join(about("x", "axle 0", 1.0) + about("x", "axle 1", 1.0)) + "\n]\n"


def minecart():
    """An open iron tub to sit in, wider at the rim, on four flanged wheels; along z."""
    m = Parts("minecart", w=256)
    m.box((7, 13, 3), (18, 2, 26), wood("cart floor", 6))
    for x, a in ((5, 8), (25, -8)):
        m.box((x, 13.5, 2), (2, 14, 28), tub("wrought iron", 4), (0, 0, a), "cart side")
    for z, a in ((1.5, -6), (28.5, 6)):
        m.box((6, 13.5, z), (20, 14, 2), tub("wrought iron", 4), (a, 0, 0), "cart end")
    m.box((7, 17, 19), (18, 2, 8), wood("cart seat"))
    undercarriage(m)
    return m.write("hematite", "an open iron tub with a plank seat on four wheels", item=0.8, more=rolls())


def ore_cart():
    """A deep box of oak boards strapped with iron, on the same wheels; along z."""
    m = Parts("ore cart", w=256)
    m.box((6.9, 13.2, 3), (18, 2, 26), wood("ore floor", 6))
    for x in (5, 25):
        m.box((x, 13, 2), (2, 19, 28), boards(("ore side", x), 4), share="ore side")
        for z in (5, 15, 25):
            m.box((x - 0.5, 12.5, z), (3, 20, 2), metal("ore strap", ramp="wrought iron"), share="ore strap")
    for z in (2, 28):
        m.box((7, 13, z), (18, 19, 2), boards(("ore end", z), 4), share="ore end")
    for x in (4.6, 24.6):
        m.box((x, 31, 1.6), (3, 2, 29), metal("ore rim", ramp="wrought iron"), share="ore rim")
    for z in (1.6, 27.6):
        m.box((7.1, 31.1, z + 0.1), (18, 2, 3), metal("ore rim end", ramp="wrought iron"), share="ore rim end")
    undercarriage(m)
    return m.write("log", "a deep box of oak boards strapped with iron on four wheels", item=0.8, more=rolls())


def dial(face, x, y, w, h):
    """A gauge's face: cream, ticks round it, a red needle."""
    dx, dy = x - (w - 1) / 2, (h - 1) / 2 - y
    r = math.hypot(dx, dy)
    if r > 5.6:
        return pc.R("bronze", 4.0)
    if abs(dx - dy) < 0.8 and -1 <= dx <= 4:
        return pc.R("ember", 4)
    return tone("wrought iron", 1) if r > 4.4 and (x + y) % 2 and dy > -3 else pc.R("fat", 6.5)


def windings(key, across=False):
    """A coil of copper wire, its turns one over another (`across`: along the box's length)."""
    def p(face, x, y, w, h):
        k = x if across else y
        return pc.R("copper nugget", (5.6 if k // 2 % 2 else 3.4) - (0.8 if face == "bottom" else 0.0))
    return p


def strapped_cable(name, joint, width, thick, note, stripe=None):
    """A cable as a flat strap through the cell: a cloth joint, a strap to every electric block, and a copper
    terminal only at a run's end (the model's `end` part, shown when the opposite side is joined). `stripe`: a ramp
    whose bright line runs down the middle of every face of the cloth (the refined cable's mark)."""
    m = Parts(name)
    plain = lambda key: lambda face, x, y, w, h: pc.R("coal lump", 2.6 + 1.2 * ((x + y) % 3 == 0) + 0.5 * pc.rnd(key, face, x, y))
    striped = lambda key: lambda face, x, y, w, h: pc.R(stripe, 5 + 0.6 * pc.rnd(key, face, x, y)) if min(w, h) > 2 and (h - 1) // 2 <= y <= h // 2 else plain(key)(face, x, y, w, h)
    cloth = striped if stripe else plain
    copper = lambda key: metal(("cable", key), ramp="copper nugget")
    j = joint
    m.box((16 - j / 2, 16 - j / 2, 16 - j / 2), (j, j, j), cloth("joint"))
    w, t = width, thick
    end = 6 if j <= 8 else 8
    for side, arm_at, arm_size, end_at, end_size in [
            ("+x", (20, 16 - t / 2, 16 - w / 2), (12, t, w), (16 + j / 2, 16 - end / 2, 16 - end / 2), (2, end, end)),
            ("-x", (0, 16 - t / 2, 16 - w / 2), (12, t, w), (16 - j / 2 - 2, 16 - end / 2, 16 - end / 2), (2, end, end)),
            ("+y", (16 - w / 2, 20, 16 - t / 2), (w, 12, t), (16 - end / 2, 16 + j / 2, 16 - end / 2), (end, 2, end)),
            ("-y", (16 - w / 2, 0, 16 - t / 2), (w, 12, t), (16 - end / 2, 16 - j / 2 - 2, 16 - end / 2), (end, 2, end)),
            ("+z", (16 - w / 2, 16 - t / 2, 20), (w, t, 12), (16 - end / 2, 16 - end / 2, 16 + j / 2), (end, end, 2)),
            ("-z", (16 - w / 2, 16 - t / 2, 0), (w, t, 12), (16 - end / 2, 16 - end / 2, 16 - j / 2 - 2), (end, end, 2))]:
        m.part(f"link{side}", [4, 4, 4])
        m.box(arm_at, arm_size, cloth(side))
        m.part(f"end{side}", [4, 4, 4])
        m.box(end_at, end_size, copper(("end", side)))
    return m.write("copper", note)


def copper_cable():
    """A thin flat cable in black cloth, a copper splice and a terminal lug at every face."""
    return strapped_cable("copper cable", 8, 6, 4, "a thin cable in black cloth, a copper splice and a terminal lug")


def thick_cable():
    """The copper cable's twin, wider and thicker: a bigger splice, the same cloth, still a strap not a pipe."""
    return strapped_cable("thick cable", 12, 10, 6, "a thick cable in black cloth, a big copper splice and lugs")


def refined_cable():
    """The thick cable's twin of refined copper ([draft]): the same strap, a bright copper stripe down its cloth."""
    return strapped_cable("refined cable", 12, 10, 6, "a thick cable in black cloth with a copper stripe, refined copper inside", stripe="copper nugget")


def bare_wire():
    """Bare copper wire ([draft]): a thin round-ish copper strand through the cell, a twist of it where its arms meet; no cloth."""
    m = Parts("bare wire")
    copper = lambda key: metal(("bare", key), ramp="copper nugget")
    m.box((14, 14, 14), (4, 4, 4), copper("joint"))
    for side, at, size in [("+x", (18, 15, 15), (14, 2, 2)), ("-x", (0, 15, 15), (14, 2, 2)),
                           ("+y", (15, 18, 15), (2, 14, 2)), ("-y", (15, 0, 15), (2, 14, 2)),
                           ("+z", (15, 15, 18), (2, 2, 14)), ("-z", (15, 15, 0), (2, 2, 14))]:
        m.part(f"link{side}", [4, 4, 4])
        m.box(at, size, copper(side))
    return m.write("copper", "a thin bare copper strand, a twist where its arms meet")


def bus_bar():
    """A flat bar of bare copper through the middle of its cell, an arm to every electric block it touches (12 x 4 px, lying flat), a bolted plate where they meet."""
    m = Parts("bus bar")
    copper = lambda key: metal(("bar", key), ramp="copper nugget")
    m.box((9, 12, 9), (14, 8, 14), copper("joint"))
    m.box((13, 20, 13), (6, 1, 6), copper("bolt"))
    for side, at, size in [("+x", (18.5, 14, 10), (14, 4, 12)), ("-x", (-0.5, 14, 10), (14, 4, 12)),
                           ("+y", (10, 18.5, 14), (12, 14, 4)), ("-y", (10, -0.5, 14), (12, 14, 4)),
                           ("+z", (10, 14, 18.5), (12, 4, 14)), ("-z", (10, 14, -0.5), (12, 4, 14))]:
        m.part(f"link{side}", [4, 4, 4])
        m.box(at, size, copper(side))
    return m.write("copper", "a flat bar of bare copper, a bolted plate in its middle")


def pipe_end(side, paint, rim="copper nugget", bore=3.5, ring=5.0):
    """A pipe flange's outward face: a dark bore, a bright rim, four bolt heads and the metal round them."""
    def p(face, x, y, w, h):
        cx, cy = (w - 1) / 2, (h - 1) / 2
        r = math.hypot(x - cx, y - cy)
        if r < bore:
            return pc.R("coal lump", 1)
        if r < ring:
            return pc.R(rim, 2)
        if r > 6.4:
            for bx, by in ((3, 3), (w - 4, 3), (3, h - 4), (w - 4, h - 4)):
                if abs(x - bx) < 0.6 and abs(y - by) < 0.6:
                    return pc.R(rim, 7)
        return paint(face, x, y, w, h)
    return p


# The copper pipe (the developer's reference, 2026-12-14: Create's): painted in pixels of two, the grain of the blocks round it.
# Tones of `pipe copper`: K the dark of the bore, D dark to H light.
PIPE_TONES = {"K": "coal lump r1", "k": "coal lump r2", "D": "pipe copper dark", "S": "pipe copper shade", "M": "pipe copper", "L": "pipe copper lit", "H": "pipe copper light"}
# a tube's side, its length across: dark long edges, and a worn key pattern down its middle
TUBE = ["SSSSSSSSSS",
        "MMMMMMMMMM",
        "LLLLLLLLLL",
        "LLHHHHHLLL",
        "LHHMMMHHLL",
        "LLMMHMMHHL",
        "LLLHHHHHLL",
        "LLLLLLLLLL",
        "MMMMMMMMMM",
        "DDDDDDDDDD"]
# a corner's or a crossing's: a plate with its edges worn bright
HUB = ["SMMMMMMMMS",
       "MLLLLLLLLM",
       "MLHHHHHHLM",
       "MLHLLLLMLM",
       "MLHLMMLMLM",
       "MLHLMMLMLM",
       "MLHLLLLMLM",
       "MLMMMMMMLM",
       "MLLLLLLLLM",
       "SDDDDDDDDS"]
# a flange's end, the bore in it
FLANGE = ["MLLLLLLLLLLM",
          "LMSSSSSSSSML",
          "LSDDDDDDDDSL",
          "LSDKKKKKKDSL",
          "LSDKKKKKKDSL",
          "LSDKKKKKKDSL",
          "LSDKKKKKKDSL",
          "LSDKKKKKKDSL",
          "LSDkkkkkkDSL",
          "LSDDDDDDDDSL",
          "LMSSSSSSSSML",
          "MLLLLLLLLLLM"]


def art(rows, across=True, dim=0):
    """A face painted from `rows`, a letter two pixels (`PIPE_TONES`, "." none), turned a quarter where not `across`, `dim` tones darker."""
    tones = "DSMLH"

    def p(face, x, y, w, h):
        c = rows[y // 2][x // 2] if across else rows[x // 2][y // 2]
        if c in tones:
            c = tones[max(0, tones.index(c) - dim)]
        return PIPE_TONES.get(c, c if len(c) > 1 else None)
    return p


def pipe_sides(axis, rows, end=None):
    """The paints of a box's faces (`sides`) for a tube along `axis` ("x", "y" or "z"): `rows` laid along it on its four sides, the one
    underneath darker, `end` on its two ends."""
    across = {"x": {"top": True, "bottom": True, "+z": True, "-z": True}, "z": {"top": False, "bottom": False, "+x": True, "-x": True},
              "y": {"+x": False, "-x": False, "+z": False, "-z": False}}[axis]
    sides = {f: art(rows, a, 1 if f == "bottom" else 0) for f, a in across.items()}
    for f in ("+x", "-x", "top", "bottom", "+z", "-z"):
        sides.setdefault(f, art(end or FLANGE))
    return sides


# the same tones in bronze, for what stands on the pipes' copper
BRASS = {"D": pc.R("bronze", 1), "S": pc.R("bronze", 2), "M": pc.R("bronze", 3), "L": pc.R("bronze", 4), "H": pc.R("bronze", 6)}


def plated(key, tones=PIPE_TONES):
    """The pipes' metal on a box of any size, in their pixels of two: a worn rim, a light plate inside it with a rivet in each corner."""
    def p(face, x, y, w, h):
        i, j, n, m = x // 2, y // 2, (w + 1) // 2, (h + 1) // 2
        ring = min(i, n - 1 - i, j, m - 1 - j)
        big = min(n, m) >= 6
        if ring == 0:
            c = "D" if j == m - 1 else "S" if i in (0, n - 1) and j == 0 else "M"
        elif big and ring == 1:
            c = "L"
        elif big and ring == 2:
            c = "D" if i in (2, n - 3) and j in (2, m - 3) else "H" if i == 2 or j == 2 else "M"
        else:
            c = "M" if pc.rnd(key, face, i, j) > 0.85 else "L"
        if face == "bottom":
            c = "DSMLH"[max(0, "DSMLH".index(c) - 1)]
        return tones[c]
    return p


def sockets(m, sides, thick, lo=0):
    """A pipe's flange standing on each of `sides` (as `pipe_arms` draws one), `thick` px out to the cell's face, so what a pipe
    joins has the pipes' own joint (ADR 0476); `lo` px further out, over the cell beside."""
    for side in sides:
        sign, axis = side
        at, size = along(axis, (32 - thick + lo if sign == "+" else -lo, 4, 4), (thick, 24, 24))
        near = "H" if thick < 4 else "DH" if sign == "-" else "HD"
        m.box(at, size, art(FLANGE), sides=pipe_sides(axis, [near] * 12), share=f"socket {side}")


def along(axis, at, size):
    """A box given along x, laid along `axis`: the same box with its x the axis's."""
    k = "xyz".index(axis)
    turn = lambda v: tuple(v[(i - k) % 3] for i in range(3))
    return turn(at), turn(size)


BORE = ["SSSSSSSSSS",
        "SMMMMMMMMS",
        "SMSSSSSSMS",
        "SMSDDDDSMS",
        "SMSDkkDSMS",
        "SMSDkkDSMS",
        "SMSDDDDSMS",
        "SMSSSSSSMS",
        "SMMMMMMMMS",
        "SSSSSSSSSS"]


def pipe_arms(m):
    """Where the pipe joins on a side: a pixel of tube in the flange's shadow, and the flange, 24 px across and 4 thick."""
    for axis in "xyz":
        for sign, stub, rim in [("+", 26, 28), ("-", 4, 0)]:
            m.part(f"link{sign}{axis}", [4, 4, 4])
            at, size = along(axis, (stub, 6, 6), (2, 20, 20))
            # (its inner end seen through a clear pipe's window: a copper ring round the dark of the bore)
            m.box(at, size, art(HUB), sides=pipe_sides(axis, list("SMMMMMMMMD"), BORE))
            at, size = along(axis, (rim, 4, 4), (4, 24, 24))
            # (dark where it meets the next one, bright behind: two flanges read as two rims and a seam, on an upright pipe too)
            near = ["DS"] + ["DH" if sign == "-" else "HD"] * 10 + ["DD"]
            near = near if sign == "-" else [near[0][::-1]] + near[1:]
            m.box(at, size, art(FLANGE), sides=pipe_sides(axis, near))


def copper_pipe():
    """A chunky copper tube 20 px across, a flange at each end of every block, its bore dark where it is open; a worn plate where it
    turns or crosses."""
    m = Parts("copper pipe")
    for axis in "xzy":
        m.part(f"run {axis}", [4, 4, 4])
        m.box((6, 6, 6), (20, 20, 20), art(HUB), sides=pipe_sides(axis, TUBE))
    m.part("hub", [4, 4, 4])
    m.box((6, 6, 6), (20, 20, 20), art(HUB))
    pipe_arms(m)
    return m.write("copper", "a chunky copper tube with a flange at each end, a worn plate where it turns")


# a clear pipe's side, its length across: the tube's long edges, a pale frame, the opening with a glint on the glass
WINDOW = ["SSSSSSSSSS",
          "IWWWWWWWWI",
          "W........W",
          "W.gg.....W",
          "W.g......W",
          "W........W",
          "W......g.W",
          "W........W",
          "iIIIIIIIIi",
          "DDDDDDDDDD"]
# and where it turns or crosses: the same in a plate's edges
PORT = ["SMMMMMMMMS",
        "MIWWWWWWIM",
        "MW......WM",
        "MW.gg...WM",
        "MW.g....WM",
        "MW......WM",
        "MW....g.WM",
        "MW......WM",
        "MiIIIIIIiM",
        "SDDDDDDDDS"]
PIPE_TONES.update({"i": "ice shade", "I": "ice", "W": "ice light", "g": "snow"})


def fluid(part, tones):
    """Column `i` of what flows in the bore (12 of them, then round again), row `y` of 8: streaks along the flow in five `tones`."""
    def tone(i, y, side):
        t = 2
        for k in range(6):
            row, start, n = int(pc.rnd(part, side, k) * 8), int(pc.rnd(part, side, k, "s") * 12), 4 + int(pc.rnd(part, side, k, "n") * 4)
            if y == row and (i - start) % 12 < n:
                t = 3 if k % 2 else 1
                if k == 1 and (i - start) % 12 in (1, 2):
                    t = 4
        return tones[t]
    return tone


def clear_pipe():
    """The copper pipe a wrench made clear: its tube cut open on every side in a pale frame, and what is in it in slices across the bore,
    which the client moves along and fills as the server tells (`models::bore`)."""
    m = Parts("clear pipe")
    sides = {"x": ("top", "bottom", "+z", "-z"), "y": ("+x", "-x", "+z", "-z"), "z": ("top", "bottom", "+x", "-x")}
    planes = {"+x": ((26, 6, 6), (0, 20, 20)), "-x": ((6, 6, 6), (0, 20, 20)), "top": ((6, 26, 6), (20, 0, 20)), "bottom": ((6, 6, 6), (20, 0, 20)),
              "+z": ((6, 6, 26), (20, 20, 0)), "-z": ((6, 6, 6), (20, 20, 0))}
    for axis in "xzy":
        m.part(f"run {axis}", [4, 4, 4])
        for f in sides[axis]:
            # (a plane has its painting on its positive face's rectangle)
            m.box(*planes[f], pipe_sides(axis, WINDOW)[f], share=f"{axis}{f}")
    for f, name in [("+x", "+x"), ("-x", "-x"), ("top", "+y"), ("bottom", "-y"), ("+z", "+z"), ("-z", "-z")]:
        m.part(f"hub{name}", [4, 4, 4])
        m.box(*planes[f], art(PORT))
    pipe_arms(m)
    blue = ["pipe water dark", "pipe water shade", "pipe water", "pipe water lit", "pipe water light"]
    white = ["snow shade", "snow shade", "snow", "snow lit", "snow light"]
    for part, tones in [("water", blue), ("steam", white)]:
        m.part(part, [4, 4, 4])
        tone = fluid(part, tones)
        for i in range(12):
            # (the slices' ends meet the next's: none painted, but for the caps)
            m.box((4 + 2 * i, 8, 8), (2, 16, 16), lambda face, x, y, w, h: None,
                  sides={f: (lambda face, x, y, w, h, i=i, f=f: tone(i, y // 2, f)) for f in ("top", "bottom", "+z", "-z")})
        for x in (6, 26):
            m.box((x, 8, 8), (0, 16, 16), lambda face, x, y, w, h: tone(x // 2, y // 2, "cap"))
    return m.write("copper", "the copper pipe cut open in pale frames, what flows in it in slices across its bore")


def lagged_pipe():
    """The copper pipe (ADR 0445) wrapped in plant fibre between its flanges: a sleeve 22 px across, bound with cord."""
    m = Parts("lagged pipe")

    def fibre(axis):
        def p(face, x, y, w, h):
            i, j = x // 2, y // 2
            # (the windings go round the pipe: across its length)
            k = {"x": i, "y": j, "z": i if face in ("+x", "-x") else j}.get(axis, i + j)
            t = 4.6 - (1.6 if k % 3 == 2 else 0.0) + 0.9 * (pc.rnd("lagging", face, i, j) - 0.5) - (1.0 if face == "bottom" else 0.0)
            return pc.R("cord", t - 1) if axis and k in (2, 8) else pc.R("reed", t)
        return p
    for axis in "xzy":
        m.part(f"run {axis}", [4, 4, 4])
        m.box((5, 5, 5), (22, 22, 22), fibre(axis))
    m.part("hub", [4, 4, 4])
    m.box((5, 5, 5), (22, 22, 22), fibre(None))
    pipe_arms(m)
    return m.write("copper", "the copper pipe wrapped in plant fibre between its flanges")


def pressure_tank():
    """A tank in the pipes' style (ADR 0476): riveted copper plates in a bronze frame, and a pipe's flange on every face, since
    pipes join it on any."""
    m = Parts("pressure tank", w=256)
    m.box((2, 2, 2), (28, 28, 28), plated("tank"))
    for axis in "xyz":
        for u in (1, 26):
            for v in (1, 26):
                # (a hair apart an axis, and the ends further out, so no two faces lie on one plane at a corner)
                k = 0.02 * "xyz".index(axis)
                at, size = along(axis, (0.94, u - k, v - k), (30, 5, 5))
                m.box(at, size, plated(("tank frame", axis), BRASS), share=f"tank frame {axis}")
    sockets(m, ["+x", "-x", "+y", "-y", "+z", "-z"], 2)
    return m.write("copper", "a riveted copper tank in a bronze frame, a pipe flange on every face")


def electric_lamp(lit, dim=False):
    """A big glass bulb on a bronze socket, an iron cage of four bars over it; `lit`, full of light (the effect `lamp glow`),
    or `dim` with a fainter glow (`lamp glow dim`, ADR 0442)."""
    m = Parts("electric lamp dim" if dim else "electric lamp lit" if lit else "electric lamp")
    iron = lambda key: metal(("lamp", key), ramp="wrought iron")
    bronze = lambda key: metal(("lamp", key), ramp="bronze")
    m.box((7, 0, 7), (18, 3, 18), iron("foot"))
    m.box((11, 2.8, 11), (10, 5, 10), bronze("socket"))
    def glass(face, x, y, w, h):
        return pc.R("glint", 7) if x == 2 and 1 < y < h - 2 else pc.R("tin", 6) if x in (0, w - 1) or y in (0, h - 1) else None
    m.box((13, 7.6, 13), (6, 3, 6), glass)
    m.box((9, 10.4, 9), (14, 13, 14), glass)
    m.box((11, 23.2, 11), (10, 3, 10), glass)
    if not lit:
        m.box((15, 10, 15), (2, 9, 2), lambda face, x, y, w, h: pc.R("copper nugget", 4.5 if y % 2 else 2.5))
    for k, (x, z) in enumerate([(7, 15), (23, 15), (15, 7), (15, 23)]):
        m.box((x + 0.3 * (16 - x - 1) / 8, 2.9, z + 0.3 * (16 - z - 1) / 8), (2, 26, 2), iron("bar"), share="lamp bar")
    m.box((6.8, 28, 14.8), (19, 2, 3), iron("top one"))
    m.box((14.8, 28.2, 6.8), (3, 2, 19), iron("top two"))
    glow = """
[[point]]
name = "bulb"
part = "body"
at = [4.0, 4.2, 4.0]

[[state]]
name = "placed"
effects = [{ effect = "lamp glow", point = "bulb" }]
"""
    if dim:
        glow = glow.replace('"lamp glow"', '"lamp glow dim"')
    return m.write("copper", "a glass bulb in an iron cage" + (", dimly alight" if dim else ", alight" if lit else ""), more=glow if lit or dim else "")


def dynamo():
    """An early dynamo nearly two blocks tall, the shaft through it along x: two upright iron cores wound with copper under a heavy yoke, their
    pole shoes round the armature on the shaft, and in front of it the commutator under its brushes."""
    m = Parts("dynamo", w=256, turn=[0, -90, 0])
    iron = lambda key: metal(("dynamo", key), ramp="wrought iron")
    bronze = lambda key: metal(("dynamo", key), ramp="bronze")
    m.box((1, 0, 1), (30, 4, 30), wood("dynamo bed", 6))
    m.box((6, 3.8, 3), (17, 3, 26), iron("foot"))
    for k, z in enumerate([2, 21]):
        # a pole shoe, hollowed round the armature by its two lips, and the core over it in its coil between two flanges
        m.box((7, 6.6, z), (15, 20, 9), iron(("shoe", k)))
        m.box((7.4, 21, 10.6 if k == 0 else 18.4), (14, 5, 3), iron(("lip over", k)))
        m.box((7.4, 6.8, 10.6 if k == 0 else 18.4), (14, 4, 3), iron(("lip under", k)))
        m.box((6, 26.4, z - 1), (17, 2, 11), bronze(("flange under", k)))
        m.box((7, 28.2, z), (15, 20, 9), windings(("coil", k)))
        m.box((8, 28.1, z - 0.8), (13, 20, 10), windings(("coil wide", k)))
        m.box((6, 47.9, z - 0.7), (17, 2, 11), bronze(("flange over", k)))
    m.box((5, 49.8, 1), (19, 9, 30), iron("yoke"))
    for k, z in enumerate([5, 24]):
        m.box((12.5, 58.5, z), (4, 2, 4), bronze(("yoke bolt", k)))
    # the maker's plate, and two terminals on the yoke
    m.box((4.5, 52, 11), (1, 5, 10), bronze("plate"))
    # bearings, the far one past the commutator
    for k, x in enumerate([1.2, 27.8]):
        m.box((x, 3.7, 11), (3, 8, 10), iron(("bearing foot", k)))
        m.box((x - 0.2, 11.5, 11.4), (3, 9, 9), bronze(("bearing", k)))
    # the brushes: copper gauze held down on the commutator from either side, a lead from each up to its coil
    for k, z in enumerate([6.8, 21.2]):
        m.box((24.2, 15, z), (3, 2, 4), metal(("brush", k), ramp="native copper"))
        m.box((24.7, 16.8, z + 1), (2, 13, 2), lambda face, x, y, w, h: pc.R("coal lump", 2.6 + (y % 3 == 0)))
        m.box((21.8, 29.4, z + 1.1), (5, 2, 2), lambda face, x, y, w, h: pc.R("coal lump", 2.8))
    m.part("shaft", [4, 4, 4])
    axle(m, "dynamo axle")
    disc(m, 8, 13, 9, windings("armature", True), (16, 16), "dynamo armature")
    def bars(face, x, y, w, h):
        return pc.R("native copper", 5.5 if (x if w > h else y) % 2 else 2.2)
    disc(m, 23.4, 4, 11, bars, (16, 16), "dynamo commutator")
    ends(m, "dynamo coupling")
    return m.write("copper", "two tall coils under an iron yoke, the armature between their feet", more=working(about("x", "shaft")))


def vacuum_pump():
    """A vacuum pump driven by a motor, a block and a half tall: the wound motor on an iron bed turns a wheel, behind it two bronze barrels whose
    pistons go up and down in turn, and on the table over the motor a tube under a glass bell, a gauge beside it."""
    m = Parts("vacuum pump", w=256)
    iron = lambda key: metal(("vacuum", key), ramp="wrought iron")
    bronze = lambda key: metal(("vacuum", key), ramp="bronze")
    copper = lambda key: metal(("vacuum", key), ramp="copper nugget")
    m.box((1, 0, 1), (30, 3, 30), iron("bed"))
    motor = (10.5, 9.5)
    disc(m, 7, 13, 13, iron("motor"), motor, "vacuum motor")
    for k, x in enumerate([4.5, 20.2]):
        disc(m, x, 2, 11, windings("motor end"), motor, "vacuum motor end")
    m.box((8, 2.8, 4), (11, 3, 11), iron("motor foot"))
    # the table on four legs
    for k, (x, z) in enumerate([(2, 1.6), (27, 1.6), (2, 16), (27, 16)]):
        m.box((x, 2.9, z), (3, 16, 3), iron(("leg", k)))
    m.box((1.5, 18.6, 1.2), (29, 2, 18), bronze("table"))
    # the bell: clear glass, its edges and a streak of light drawn
    def glass(face, x, y, w, h):
        if face == "bottom":
            return None
        if face == "top":
            return pc.R("glint", 6.5) if x in (0, w - 1) or y in (0, h - 1) else None
        return pc.R("glint", 7) if x == 2 and 2 < y < h - 5 else pc.R("tin", 6.5) if x in (0, w - 1) or y in (0, h - 1) else None
    m.box((6, 20.5, 4), (12, 17, 12), glass)
    m.box((8, 37.4, 6), (8, 3, 8), lambda face, x, y, w, h: pc.R("tin", 6.3) if face != "bottom" else None)
    m.box((10.5, 40.2, 8.5), (3, 3, 3), metal("bell knob", ramp="tin"))
    m.box((5, 20.4, 3), (14, 1, 14), copper("bell seat"))
    m.box((10, 21.3, 8), (4, 3, 4), wood("tube foot"))
    m.box((10.5, 24.2, 8.5), (3, 8, 3), lambda face, x, y, w, h: pc.R("ember", 6.5) if x == 1 and 1 < y < 6 else pc.R("tin", 6) if (x + y) % 2 else None)
    # the pipe from the bell to the barrels, and its gauge
    m.box((22, 20.5, 8), (3, 9, 3), copper("gauge pipe"))
    m.box((19.8, 29.2, 7.3), (7, 7, 4), bronze("gauge"), sides={"-z": dial, "+z": dial})
    m.box((22.2, 21, 10.8), (3, 3, 12), copper("pipe back"))
    # the barrels, eight sided
    for k, x in enumerate([4, 19]):
        m.box((x, 2.8, 21.5), (9, 23, 7), bronze(("barrel", k)))
        m.box((x + 1, 2.7, 20.5), (7, 23, 9), bronze(("barrel wide", k)))
        m.box((x - 0.5, 25.4, 20.2), (10, 2, 10), iron(("cap", k)))
    m.box((12.8, 22, 23.5), (7, 3, 3), copper("cross pipe"))
    for k, x in enumerate([8, 23]):
        m.part(f"piston {k}", [4, 4, 4])
        m.box((x - 0.5, 23, 24), (2, 14, 2), metal(("vacuum rod", k), ramp="steel"))
        m.box((x - 2.5, 36.6, 23), (6, 3, 4), iron(("rod head", k)))
    m.part("wheel", [4, motor[0] / 4, motor[1] / 4])
    m.box((3, motor[0] - 0.9, motor[1] - 0.9), (27, 2, 2), metal("motor axle", ramp="steel"))
    disc(m, 23.4, 3, 14, iron("wheel"), motor, "vacuum wheel")
    disc(m, 23, 4, 5, bronze("wheel hub"), motor, "vacuum wheel hub")
    m.box((26.2, motor[0] + 2.5, motor[1] - 1), (2, 2, 2), bronze("crank pin"))
    n, secs = 12, 1.0
    keys = about("x", "wheel", secs)
    for part, way in [("piston 0", 1), ("piston 1", -1)]:
        keys += [f'  {{ part = "{part}", t = {secs * k / n:.4f}, move = [0, {way * 0.9 * math.cos(2 * math.pi * k / n):.4f}, 0] }},' for k in range(n + 1)]
    return m.write("copper", "two bronze barrels behind a motor, a tube under a glass bell on top", more=working(keys, secs).replace("its shaft does", "it has work and power by wire"))


if __name__ == "__main__":
    files = water_wheel() + wooden_shaft() + crusher() + portable_boiler() + gearbox() + sawmill() + trip_hammer() + wire_drawer() + chute() + bellows() + blast_furnace() + steel_boiler() + steel_boiler_interface() + safety_valve() + boiler_valve() + boiler_wall() + boiler_intake() + generator() + shaft_outlet() + pump() + pump(electric=True) + pump_intake() + flywheel() + clutch(True) + clutch(False) + upright_shaft() + step_gear() + conveyor() + prospecting_drill() + rail() + rail_curve() + rail_slope() + driven_rail() + minecart() + ore_cart() + copper_cable() + thick_cable() + refined_cable() + bare_wire() + bus_bar() + pressure_tank() + copper_pipe() + clear_pipe() + lagged_pipe() + electric_lamp(False) + electric_lamp(True) + electric_lamp(True, dim=True) + dynamo() + vacuum_pump()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
