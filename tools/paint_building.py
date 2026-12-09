#!/usr/bin/env python3
"""Make the building and decorating models (ADR 0419): data/models/<name>.toml as painted boxes and <name>.png their
painting, at 32 pixels a metre, from data/palette.toml's colours (tools/paint_clutter.py's painter and paints).
Every file goes on data/drafts.txt.

    python -I tools/paint_building.py [family ...]   (1 to 6; none: all)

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

# --- the look pass (2026-12-09, the developer: "Make our new blocks look more pretty"): real grain, bark, worn metal,
# laid stone, glazed clay, every box's edges bevelled (lit along its top, shaded along its foot), so the boxes read
# as made things rather than noise. pc's own wood, metal and stone stay as they were for the older models. ---
import math  # noqa: E402

pc.RAMPS.update({"terracotta": pc.rich_rgb(16, 0.72, 0.02), "walnut": pc.rich_rgb(24, 0.5, -0.12),
                 "indigo": pc.rich_rgb(222, 0.6, -0.04), "glaze green": pc.rich_rgb(150, 0.42, 0.02)})
pc.PAL = pc.ramps()
_wood0, _metal0, _stone0, _stones0 = pc.wood, pc.metal, pc.stone, pc.stones


def shade(c, dt):
    """A palette name `<ramp> r<k>` moved `dt` tones along its ramp."""
    if not c or dt == 0 or " r" not in c:
        return c
    ramp, k = c.rsplit(" r", 1)
    return pc.R(ramp, int(k) - 1 + dt) if k.isdigit() else c


def bevel(paint, lit=1.0, dark=0.8):
    """`paint` with its edges worked: a face's top row and a top face's rim catch the light, a side's foot row and
    its last column fall into shade, so every box reads rounded off rather than cut."""
    def p(face, x, y, w, h):
        c = paint(face, x, y, w, h)
        if face == "top":
            return shade(c, round(lit) if w > 3 and h > 3 and min(x, y, w - 1 - x, h - 1 - y) == 0 else 0)
        if face == "bottom":
            return c
        dt = 0.0
        if h > 2 and y == 0:
            dt += lit
        elif h > 3 and y == h - 1:
            dt -= dark
        if w > 2 and x == w - 1:
            dt -= dark * 0.6
        return shade(c, round(dt))
    return p


def grain(seed, plank=0, ramp="bench wood", tone=4.6):
    """Sawn wood with real grain: lines along the face's long way, each its own tone, a wavy darker growth ring
    every few, a rare knot; a post's top shows end grain in rings; `plank`: a top's boards, a seam every that many."""
    ph = pc.rnd(seed, "phase") * 6.3

    def p(face, x, y, w, h):
        fine = (pc.rnd(seed, face, x, y) - 0.5) * 0.4
        if face == "bottom":
            return pc.R(ramp, 1.8 + fine)
        if face == "top" and not plank and max(w, h) <= 8 and abs(w - h) <= 2:
            d = math.hypot(x - (w - 1) / 2, y - (h - 1) / 2)
            return pc.R(ramp, tone + 0.4 - (1.1 if int(d * 1.5 + ph) % 2 else 0) - 0.5 * (d > min(w, h) / 2 - 0.6) + fine)
        along, across = (x, y) if (face == "top" or w >= h) else (y, x)
        base = tone + 0.7 if face == "top" else tone - 1.6 * y / max(1, h - 1)
        line = (pc.rnd(seed, face, "line", across) - 0.5) * 1.1
        ring = math.sin((across + 1.4 * math.sin(along * 0.19 + ph)) * 1.25 + ph)
        t = base + line + fine - (1.0 if ring > 0.8 else 0)
        long = w if (face == "top" or w >= h) else h
        if long > 12:
            kx, ky = int(pc.rnd(seed, face, "kx") * long), int(pc.rnd(seed, face, "ky") * 7)
            dk = math.hypot((along - kx) * 0.6, across - ky)
            t -= 2.2 if dk < 0.9 else (0.8 if dk < 2.0 else 0)
        if face == "top" and plank and (y % plank == plank - 1 or (x + 11 * (y // plank)) % 17 == 0):
            t -= 2.0
        return pc.R(ramp, t)
    return bevel(p)


def bark(seed, ramp="broadleaf bark", wood="bench wood"):
    """A round log seen as a box: deep furrows running up its sides that wander and split, a lit ridge beside each;
    its top a sawn end, rings inside a rim of bark."""
    ph = pc.rnd(seed, "phase") * 6.3

    def p(face, x, y, w, h):
        fine = (pc.rnd(seed, face, x, y) - 0.5) * 0.6
        if face in ("top", "bottom"):
            d = math.hypot(x - (w - 1) / 2, y - (h - 1) / 2)
            if d > min(w, h) / 2 - 1:
                return pc.R(ramp, 2.4 + fine)
            return pc.R(wood, (4.8 if face == "top" else 2.5) - (0.9 if int(d * 1.4 + ph) % 2 else 0) + fine)
        col = x + 0.9 * math.sin(y * 0.33 + pc.rnd(seed, face, "c", x // 3) * 6.3)
        f = (col + ph) % 3.0
        t = 4.4 - 1.4 * y / max(1, h - 1) + fine
        t += -2.2 if f < 0.8 else (0.9 if f < 1.6 else 0)
        if pc.rnd(seed, face, "lichen", x // 2, y // 2) > 0.985:
            return pc.R("glaze green", 4 + fine)
        return pc.R(ramp, t - 0.6 * (x == 0 or x == w - 1))
    return p


def metal(seed, edge=None, ramp="copper nugget", span=None):
    """pc's cast metal, worked and worn: bevelled edges, a few bright scratches; wrought iron rust in its lower rows,
    copper verdigris, steel clean."""
    base = _metal0(seed, edge, ramp, span)

    def p(face, x, y, w, h):
        c = base(face, x, y, w, h)
        r = pc.rnd(seed, face, x, y, "wear")
        low = y / max(1, h - 1) if face not in ("top", "bottom") else 0.5
        if ramp == "wrought iron" and r < 0.008 + 0.035 * low * low:
            return pc.R("iron pebble", 2.2 + 1.5 * pc.rnd(seed, face, x, y, "rust"))
        if ramp == "copper nugget" and r < 0.006 + 0.04 * low * low:
            return pc.R("verdigris", 3.5 + 1.5 * pc.rnd(seed, face, x, y, "vg"))
        if r > 0.985 and face != "bottom":
            return shade(c, 2)
        return c
    return bevel(p, 1.0, 0.6)


def stone(seed, ramp="pebble", moss=0.0):
    return bevel(_stone0(seed, ramp, moss), 1.0, 0.6)


def stones(seed):
    """Dressed stones laid in courses: pc's fieldstones, every stone's top edge lit, the joints deep."""
    base = _stones0(seed)

    def p(face, x, y, w, h):
        c = base(face, x, y, w, h)
        if face not in ("top", "bottom") and y % 3 == 0 and y > 0 and c and pc.R("pebble", 0.8) != shade(c, 0):
            return shade(c, 1)
        return c
    return bevel(p, 1.0, 0.6)


def glazed(seed, ramp="terracotta", glaze=None, band=None):
    """Fired terracotta, warm and lit from above, a sheen down each side; `glaze`: a glazed ramp over the upper
    part with drips at its edge; `band`: rows (from, to) of a pale slip band."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.6
        if face == "bottom":
            return pc.R(ramp, 2 + n)
        if face == "top":
            return pc.R(glaze or ramp, 5.2 + n)
        t = 5.0 - 2.0 * y / max(1, h - 1) + n + (1.2 if w > 3 and x == w // 4 else 0) - 0.7 * (x == w - 1)
        if band and band[0] <= y < band[1]:
            return pc.R("tusk", t + 0.5)
        drip = int(h * 0.45 + 2.5 * pc.rnd(seed, face, "drip", x // 2))
        if glaze and y < drip:
            return pc.R(glaze, t + 0.6)
        return pc.R(ramp, t)
    return bevel(p, 1.0, 0.6)


def nail(m, at, size=(1, 1, 1)):
    """A forged nail's head, or a rivet: a dark iron stud."""
    m.box(at, size, lambda face, x, y, w, h: pc.R("wrought iron", 1.6 if face != "top" else 3.2))


pc.wood, pc.metal, pc.stone, pc.stones = grain, metal, stone, stones
wood = grain


def shared_faces(m):
    """engine::models' test `no_two_boxes_share_a_face`, here so a model is refused as it is made."""
    bad = []
    flat = [(b, of) for b, of in zip(m.boxes, m.of) if not any(b[2])]
    for i, ((a0, sa, _, _), pa) in enumerate(flat):
        for (b0, sb, _, _), pb in flat[i + 1:]:
            if pa != pb:
                continue
            a1, b1 = [a0[k] + sa[k] for k in range(3)], [b0[k] + sb[k] for k in range(3)]
            for ax in range(3):
                u, v = (ax + 1) % 3, (ax + 2) % 3
                if min(min(a1[u], b1[u]) - max(a0[u], b0[u]), min(a1[v], b1[v]) - max(a0[v], b0[v])) > 0 and (a0[ax] == b0[ax] or a1[ax] == b1[ax]):
                    bad.append(f"{m.name}: {a0} and {b0}, axis {ax}")
    return bad


class Built(Parts):
    def write(self, colours, note):
        bad = shared_faces(self)
        assert not bad, "faces painted twice:\n" + "\n".join(bad)
        files = super().write(colours, note)
        path = pc.OUT / f"{self.name}.toml"
        text = path.read_text(encoding="utf-8").replace("ADR 0374", "ADR 0419").replace("tools/paint_machines.py", "tools/paint_building.py")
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


def rope(seed, ramp="cord"):
    """Twisted cord: strands slanting round it, a dark line between them."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.5
        k = (x + y) % 3
        return pc.R(ramp, (2.2 if k == 0 else 4.4 + 0.7 * (k == 1)) + n)
    return p


def stick(seed):
    """A peeled hazel rod: grain along it in the twig's colour."""
    return grain(seed, ramp="twig", tone=4.4)


def wooden_fence():
    m = Built("wooden fence")
    m.box((13, 0, 13), (6, 29, 6), wood("fence post"))
    m.box((12, 29, 12), (8, 2, 8), wood("fence cap"))
    m.box((14, 31, 14), (4, 1, 4), wood("fence cap top"))

    def side(s):
        dx, dz = SIDES[s]
        for y in (9, 20):
            arm(m, s, y, 4, 2, wood(("fence rail", s, y)), 3)
            # two nails where the rail meets the post, on its near face
            if dx:
                nail(m, (16 + 5 * dx - 0.5, y + 1.5, 14.4))
            else:
                nail(m, (14.4, y + 1.5, 16 + 5 * dz - 0.5))
    joined(m, side)
    return m.write("log", "a plank fence: a capped post, two nailed rails to each side joined")


def wattle_fence():
    m = Built("wattle fence")
    m.box((15, 0, 15), (2, 31, 2), stick("wattle stake"))

    def side(s):
        dx, dz = SIDES[s]
        # a thinner stake half way, and five rods woven past it, now before it and now behind
        m.box((15.25 + 8 * dx, 0, 15.25 + 8 * dz), (2, 29, 2), stick(("wattle stake", s)))
        for k, y in enumerate((3, 8.5, 14, 19.5, 25)):
            for j, (a, b) in enumerate(((1, 8), (8, 16))):
                o = (1.2 if (k + j) % 2 else -1.2)
                lo, n = 16 + a if dx + dz > 0 else 16 - b, b - a
                paint = stick(("wattle rod", s, k, j))
                if dx:
                    m.box((lo, y, 15.5 + o), (n, 3, 1), paint)
                else:
                    m.box((15.5 + o, y, lo), (1, 3, n), paint)
    joined(m, side)
    return m.write("log", "a wattle fence: a stake, rods woven to each side joined")


def palisade():
    m = Built("palisade", w=256)
    m.box((11, 0, 11), (10, 36, 10), bark("palisade log"))
    m.box((12, 36, 12), (8, 3, 8), wood("palisade point"))
    m.box((13.5, 39, 13.5), (5, 3, 5), wood("palisade point 2"))
    m.box((15, 42, 15), (2, 2, 2), wood("palisade tip"))

    def side(s):
        dx, dz = SIDES[s]
        arm(m, s, 0, 33, 9, bark(("palisade log", s)), 5)
        m.box((13 + 10 * dx, 33, 13 + 10 * dz), (6, 3, 6), wood(("palisade point", s)))
        m.box((14.5 + 10 * dx, 36, 14.5 + 10 * dz), (3, 2, 3), wood(("palisade tip", s)))
        a = 21.5 if dx + dz > 0 else 0.5  # the lashing, short of the log's ends
        for k, y in enumerate((8, 24)):
            m.box((a, y, 11) if dx else (11, y, a), (10, 2, 10), rope(("palisade lashing", s, k)))
    joined(m, side)
    return m.write("log", "a palisade: a sharpened log taller than a block, half logs lashed to each side joined")


def stone_wall():
    m = Built("stone wall", w=256)
    m.box((10, 0, 10), (12, 27, 12), stones("wall pillar"))
    m.box((9, 27, 9), (14, 3, 14), stone("wall pillar cap", moss=0.3))
    m.box((11, 30, 11), (10, 2, 10), stone("wall pillar cap top", moss=0.2))

    def side(s):
        arm(m, s, 0, 24, 9, stones(("wall", s)), 6)
        arm(m, s, 24, 2, 11, stone(("wall cap", s), moss=0.3), 6)
        arm(m, s, 26, 1, 7, stone(("wall cap ridge", s), moss=0.2), 6)
    joined(m, side)
    return m.write("stone", "a dry stone wall: a capped pillar, a lower coped wall to each side joined")


def railing(metal_name, ramp, look):
    m = Built(f"{metal_name} railing")
    m.box((13.5, 0, 13.5), (5, 1, 5), metal(("railing foot", metal_name), None, ramp))
    m.box((15, 1, 15), (2, 30, 2), metal(("railing post", metal_name), None, ramp))
    m.box((14.5, 30, 14.5), (3, 2, 3), metal(("railing knob", metal_name), None, ramp))
    m.box((15, 32, 15), (2, 1, 2), metal(("railing knob top", metal_name), None, ramp))

    def side(s):
        dx, dz = SIDES[s]
        arm(m, s, 29, 2, 2, metal(("handrail", metal_name, s), "y+", ramp), 1)
        arm(m, s, 15, 1, 1, metal(("knee rail", metal_name, s), None, ramp), 1)
        for o in (6, 11):
            m.box((15.6 + o * dx, 3, 15.6 + o * dz), (1, 26, 1), metal(("baluster", metal_name, s, o), None, ramp))
        arm(m, s, 0, 3, 1, metal(("kick plate", metal_name, s), None, ramp), 1)
    joined(m, side)
    return m.write(look, f"a {metal_name} railing for a walkway: a post on its foot, a handrail, a knee rail, balusters and a kick plate to each side joined")


def gate(name, stile, rail, picket, note, strap):
    """A double gate across its cell's x, shut and swung open to +z: two leaves, each hung on its stile at the cell's
    edge by two iron straps, a diagonal brace behind its pickets; the leaf is drawn shut and turned about its hinge."""
    written = []
    rise = math.degrees(math.atan2(10, 13))
    for swung in (False, True):
        m = Built(f"open {name}" if swung else name)
        for k, x in enumerate((0, 29)):
            m.box((x, 0, 14.5), (3, 29, 3), stile((name, "stile", k)))
            m.box((x - 0.5, 29, 14), (4, 2, 4), stile((name, "stile cap", k)))
            leaf = [((3, y, 15), (13, 3, 2), rail((name, "rail", k, j)), (0, 0, 0)) for j, y in enumerate((8, 21))]
            leaf += [((3 + d, 5, 15.5), (2, 22, 1), picket((name, "picket", k, j)), (0, 0, 0)) for j, d in enumerate((2, 6.5, 10.5))]
            leaf.append(((1.5, 15, 16.6), (16, 2, 1), rail((name, "brace", k)), (0, 0, rise)))
            leaf += [((1.5, y + 0.5, 14.3), (6, 2, 1), strap((name, "strap", k, j)), (0, 0, 0)) for j, y in enumerate((8, 21))]
            if k == 1:
                leaf.append(((14.5, 14, 14.3), (2, 3, 1), strap((name, "latch")), (0, 0, 0)))
            for at, size, paint, turn in leaf:
                if swung:
                    at, size = rot(at, size, 1.5, 16)
                    turn = (-turn[2], 0, 0)
                if k == 1:
                    at, size = mir(at, size)
                    turn = (turn[0], 0, -turn[2])
                m.box(at, size, paint, turn)
        written += m.write("log", note + (", swung open" if swung else ""))
    return written


def tread(seed):
    """A tread plate: worn iron, short raised bars in a herringbone, the bars lit."""
    base = metal(seed, None, "wrought iron")

    def p(face, x, y, w, h):
        c = base(face, x, y, w, h)
        if face == "top" and min(x, y, w - 1 - x, h - 1 - y) > 1:
            cell = (x // 4 + y // 4) % 2
            if (cell and x % 4 in (1, 2) and y % 4 == 1) or (not cell and y % 4 in (1, 2) and x % 4 == 1):
                return shade(c, 2)
        return c
    return p


def hatch(name, panel, band, colours, note):
    """A cell's lid at its top, hinged at +z, a ring to pull it by, its bands nailed; open, it hangs down the +z
    side, rungs on it."""
    written = []
    m = Built(name)
    m.box((0, 28, 0), (32, 4, 32), panel((name, "lid")))
    for k, x in enumerate((5, 25)):
        m.box((x, 27.5, 0.5), (2, 5, 31), band((name, "band", k)))
        m.box((x - 0.5, 27, 27.8), (3, 6, 4), band((name, "hinge", k)))
        for z in (3, 10, 17, 24):
            nail(m, (x + 0.5, 32.25, z))
    m.box((13, 32, 3), (6, 1, 2), band((name, "ring plate")))
    m.box((14, 32.5, 5), (4, 1, 4), band((name, "ring")))
    written += m.write(colours, note)
    m = Built(f"open {name}")
    m.box((0, 0, 28), (32, 32, 4), panel((name, "lid")))
    for k, x in enumerate((5, 25)):
        m.box((x, 0.5, 27.5), (2, 31, 5), band((name, "band", k)))
        m.box((x - 0.5, 27.8, 27), (3, 4, 6), band((name, "hinge", k)))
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


# --- family 2: doors and windows. A door's panel stands at its cell's -z edge (the near one as it was placed) and
# swings about its -x edge; a window, a shutter, a sliding door and a pane stand across the cell's middle. ---

def glass(seed):
    """A pane: clear, but for its rim and a few streaks of glint."""
    def p(face, x, y, w, h):
        if face != "side" or x in (0, w - 1) or y in (0, h - 1):
            return pc.R("tin", 5)
        return pc.R("glint", 7) if (x + y + int(pc.rnd("streak", seed) * 7)) % 13 == 0 and pc.rnd("pane", seed, x, y) < 0.8 else None
    return p


def rot(at, size, hx, hz):
    """A box swung a quarter turn about the hinge (hx, hz), its +x going to +z."""
    (x, y, z), (sx, sy, sz) = at, size
    return (hx + hz - z - sz, y, hz + x - hx), (sz, sy, sx)


def mir(at, size):
    return (32 - at[0] - size[0], at[1], at[2]), size


def leaves(name, frame, leaf, hinge, colours, note, sides=("", "open ")):
    """`name` shut and open: `frame` its fixed boxes, `leaf` the left leaf's (mirrored for the right one), each swung
    about `hinge` when open; a box is (at, size, paint)."""
    written = []
    for swung in (False, True):
        m = Built(f"open {name}" if swung else name)
        for at, size, paint in frame:
            m.box(at, size, paint)
        for at, size, paint in leaf:
            if swung:
                at, size = rot(at, size, *hinge)
            m.box(at, size, paint)
            m.box(*mir(at, size), paint)
        written += m.write(colours, note + (", swung open" if swung else ""))
    return written


def boards(seed, every=8, ramp="bench wood"):
    """Upright boards: a dark seam every `every` pixels across, each board its own tone, the grain running up."""
    inner = grain(seed, ramp=ramp)

    def p(face, x, y, w, h):
        if face in ("top", "bottom") or w < every:
            return inner(face, x, y, w, h)
        c = inner(face, y, x, h, w)  # the grain turned upright
        if x % every == every - 1:
            return pc.R(ramp, 1.4)
        return shade(c, round((pc.rnd(seed, face, "board", x // every) - 0.5) * 1.6))
    return p


def swap(at, size):
    """A shut door's box swung open a quarter about its -x edge: x and z trade places."""
    (x, y, z), (sx, sy, sz) = at, size
    return (z, y, x), (sz, sy, sx)


def iron_door():
    iron = lambda seed: metal(seed, None, "wrought iron")  # noqa: E731
    steel = lambda seed: metal(seed, "y+", "steel")  # noqa: E731

    def banded(boxes, ys, hinges):
        for k, y in enumerate(ys):  # a band on each face, riveted on the outer one
            boxes.append(((1, y, 0), (30, 2, 1), steel(("door band out", y))))
            boxes.append(((1, y, 3), (30, 2, 1), steel(("door band in", y))))
            boxes += [((x, y + 0.5, -0.8), (1, 1, 1), None) for x in (3, 9, 15, 21, 27)]
        boxes += [((-1, y, 0.5), (2, 4, 3), steel(("door hinge", y))) for y in hinges]
        return boxes
    low = banded([((0, 0, 1), (32, 32, 2), iron("door plate")), ((23, 13, -0.6), (5, 6, 1), steel("door pull plate")), ((24, 14, -1.4), (3, 1, 1), steel("door pull")),
                  ((24, 14, 3.6), (4, 4, 1), steel("door handle"))], (5, 25), (4, 24))
    top = banded([((0, 0, 1), (9, 32, 2), iron("door left")), ((23, 0, 1), (9, 32, 2), iron("door right")), ((9, 0, 1), (14, 10, 2), iron("door sill")), ((9, 24, 1), (14, 8, 2), iron("door head"))]
                 + [((11 + 4 * k, 10, 1.5), (1, 14, 1), steel(("door bar", k))) for k in range(3)], (4, 27), (20,))
    written = []
    for half, boxes in (("", low), (" top", top)):
        for swung in (False, True):
            m = Built(("open " if swung else "") + "iron door" + half)
            for at, size, paint in boxes:
                if swung:
                    at, size = swap(at, size)
                if paint is None:
                    nail(m, at, size)
                else:
                    m.box(at, size, paint)
            written += m.write("hematite", "an iron door, banded in steel on both faces, riveted, on two hinges" + (", its top half: a barred window" if half else "") + (", swung open" if swung else ""))
    return written


def door():
    """The planks' door (ADR 0213, drawn here since 2026-12-09): upright boards, two battens and a brace on the room
    side (+z), nailed; two iron strap hinges on the outer face; a copper knob on each side."""
    rise = math.degrees(math.atan2(19, 28))
    iron = lambda seed: metal(seed, None, "wrought iron")  # noqa: E731
    boxes = [((0, 0, 0), (32, 32, 4), boards("door panel"), (0, 0, 0))]
    for k, y in enumerate((4, 26)):
        boxes.append(((1, y, 4), (30, 3, 1), wood(("door batten", k)), (0, 0, 0)))
        boxes += [((x, y + 1, 4.6), (1, 1, 1), None, (0, 0, 0)) for x in (3, 10, 21, 28)]
        boxes.append(((-0.5, y, -0.6), (15, 3, 1), iron(("door strap", k)), (0, 0, 0)))
        boxes.append(((-1, y - 0.5, -0.4), (2, 4, 3), iron(("door knuckle", k)), (0, 0, 0)))
    boxes.append(((-1, 15, 4.2), (34, 3, 1), wood("door brace"), (0, 0, rise)))
    boxes.append(((26, 15, 4.4), (2, 2, 2), metal("door knob in"), (0, 0, 0)))
    boxes.append(((26, 15, -1.6), (2, 2, 2), metal("door knob out"), (0, 0, 0)))
    written = []
    for name in ("door", "open door"):
        m = Built(name)
        for at, size, paint, turn in boxes:
            if name == "open door":
                at, size = swap(at, size)
                turn = (-turn[2], 0, 0)
            if paint is None:
                nail(m, at, size)
            else:
                m.box(at, size, paint, turn)
        written += m.write("log", "a plank door of upright boards, battened and braced, nailed, on iron straps, a copper knob each side" + (", swung open" if name == "open door" else ""))
    for f in written[::2]:
        path = pc.ROOT / f
        path.write_text(path.read_text(encoding="utf-8").replace("ADR 0419", "ADR 0213, reshaped by ADR 0419's look pass"), encoding="utf-8")
    return written


def paper(seed):
    """Washi in a screen: warm and pale, soft fibres running through it, a little darker near its foot."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.4
        fibre = pc.rnd(seed, face, y, x // 5) > 0.93
        return pc.R("tusk", 5.9 - 0.7 * y / max(1, h - 1) + n + (0.6 if fibre else 0))
    return p


def sliding_door():
    """Two screens of paper in a lattice of sticks, on two tracks across the cell's middle; open, both stand at -x."""
    written = []
    for half in ("", " top"):
        for slid in (False, True):
            m = Built(("open " if slid else "") + "sliding door" + half)
            for k, z in enumerate((14, 17)):
                x = 0 if slid or k == 0 else 16
                m.box((x + 0.5, 0.5, z + 0.25), (15, 31, 1), paper(("screen", k)))
                for j, dx in enumerate((0, 15)):
                    m.box((x + dx, 0, z), (1, 32, 1), wood(("screen stile", k, j)))
                for j, y in enumerate((0, 10, 21, 31)):
                    m.box((x + 1, y, z), (14, 1, 1), wood(("screen rail", k, j)))
                m.box((x + 7.5, 1, z - 0.1), (1, 30, 1), wood(("screen bar", k)))
                if not half:
                    m.box((x + 11, 13, z - 0.3), (2, 4, 1), metal(("screen pull", k), None, "bronze"))
            written += m.write("log", "a sliding door: two paper screens in a lattice of sticks, a bronze pull" + (", slid open" if slid else ""))
    return written


def leaded(seed):
    """Glass in lead cames: small diamond quarries, clear, a rare glint in one."""
    def p(face, x, y, w, h):
        if face != "side" or min(x, y, w - 1 - x, h - 1 - y) == 0:
            return pc.R("lead pebble", 3)
        if (x + y) % 8 == 0 or (x - y) % 8 == 0:
            return pc.R("lead pebble", 2.4 + (pc.rnd(seed, x, y) - 0.5))
        q = (x + y) // 8, (x - y) // 8
        return pc.R("glint", 7) if pc.rnd(seed, q) > 0.8 and (x + 2 * y) % 5 == 0 else None
    return p


def glass_pane():
    m = Built("glass pane")
    m.box((0, 0, 15.5), (32, 32, 1), leaded("pane"))
    return m.write("sand", "a pane of leaded glass across its cell: clear diamond quarries in lead")


def wooden_window():
    frame = [((0, 0, 14), (3, 32, 4), wood("window stile 0")), ((29, 0, 14), (3, 32, 4), wood("window stile 1")), ((3, 0, 14), (26, 3, 4), wood("window sill")), ((3, 29, 14), (26, 3, 4), wood("window head")),
             ((-1, 0.5, 11.5), (34, 2, 9), wood("window ledge")), ((-1, 31, 13), (34, 2, 6), wood("window lintel"))]
    leaf = [((3, 3, 15), (13, 2, 2), wood("casement foot")), ((3, 27, 15), (13, 2, 2), wood("casement head")), ((14, 5, 15), (2, 22, 2), wood("casement stile")),
            ((3.5, 15, 15.25), (10, 1, 1), wood("casement bar")), ((3, 5, 15.6), (11, 22, 1), glass("casement")), ((12.2, 14, 14.4), (1, 3, 1), metal("casement latch", None, "bronze"))]
    return leaves("wooden window", frame, leaf, (3, 18), "log", "a window: two glazed casements in a plank frame, a ledge under it")


def wooden_shutter():
    frame = [((0, 0, 14.5), (2, 32, 3), wood("shutter post 0")), ((30, 0, 14.5), (2, 32, 3), wood("shutter post 1"))]
    frame += [((x, y, 14), (2, 3, 4), metal(("shutter knuckle", x, y), None, "wrought iron")) for x in (1, 29) for y in (4, 24)]
    leaf = [((2, 1, 15.5), (14, 30, 1), wood("shutter board", 5))] + [((2.5, y, 15), (13, 2, 2), wood(("shutter slat", y))) for y in (3, 8, 13, 18, 23, 28)]
    leaf += [((2.2, y, 14.4), (9, 1, 1), metal(("shutter strap", y), None, "wrought iron")) for y in (5.5, 25.5)]
    return leaves("wooden shutter", frame, leaf, (2, 17.5), "log", "a pair of slatted shutters between two posts, on iron straps")


def iron_bars():
    iron = lambda seed: pc.metal(seed, None, "wrought iron")  # noqa: E731
    m = Built("iron bars")
    m.box((15, 0, 15), (2, 32, 2), iron("bar"))

    def side(s):
        dx, dz = SIDES[s]
        for y in (2, 28):
            arm(m, s, y, 2, 1, iron(("bars rail", s, y)), 1)
        for o in (6, 12):
            m.box((15.5 + o * dx, 4, 15.5 + o * dz), (1, 24, 1), iron(("bars bar", s, o)))
    joined(m, side)
    return m.write("hematite", "iron bars for a window or a cell: an upright, and two rails with two bars to each side joined")


# --- family 3: things that hold things. What one holds is drawn by the game at its row's `shows` places. ---

def soil(seed):
    """Dark crumbly earth: clods lit on top, pits between, a pale grit here and there."""
    def p(face, x, y, w, h):
        r = pc.rnd(seed, face, x, y)
        if r > 0.975:
            return pc.R("fired clay", 4.5)
        return pc.R("broadleaf bark", 2.2 + 1.6 * pc.rnd(seed, face, x // 2, y // 2) + (r - 0.5) * 0.8)
    return p


def planked(seed, every=5, ramp="bench wood"):
    """Boards laid flat across a side, a dark seam between them, each board its own tone; tops as `grain`."""
    inner = grain(seed, ramp=ramp)

    def p(face, x, y, w, h):
        c = inner(face, x, y, w, h)
        if face in ("top", "bottom"):
            return c
        if y % every == every - 1 and y < h - 1:
            return pc.R(ramp, 1.5)
        return shade(c, round((pc.rnd(seed, face, "board", y // every) - 0.5) * 1.4))
    return p


def holders():
    clay = lambda seed: glazed(seed, band=None)  # noqa: E731
    written = []
    # a terracotta pot (the developer's colour call left open by the last pass): it widens to a rolled rim
    m = Built("flower pot")
    m.box((11.5, 0, 11.5), (9, 2, 9), clay("pot foot"))
    m.box((11, 2, 11), (10, 4, 10), clay("pot belly low"))
    m.box((10.5, 6, 10.5), (11, 4, 11), glazed("pot belly high", band=(1, 2)))
    m.box((9.5, 10, 9.5), (13, 2, 13), clay("pot rim"))
    m.box((10.5, 11.5, 10.5), (11, 1, 11), soil("pot soil"))
    written += m.write("stone", "a terracotta pot, widening to a rolled rim, a pale slip line round it, soil in it")
    m = Built("planter")
    m.box((2, 0.5, 9), (28, 9, 14), planked("planter box", 3))
    for k, x in enumerate((1, 29)):
        m.box((x, 0, 8), (2, 10, 16), wood(("planter end", k)))
        m.box((x - 0.5, 10, 7.5), (3, 1, 17), wood(("planter end cap", k)))
        for z in (8.5, 21.5):
            m.box((x - 0.3 if x < 16 else x + 0.3, 1.5, z), (2, 7, 2), metal(("planter corner", k, z), None, "wrought iron"))
    m.box((3, 8.75, 10), (26, 1, 12), soil("planter soil"))
    for k, x in enumerate((8, 16, 24)):
        nail(m, (x, 6, 8.6))
    written += m.write("log", "a plank trough of soil for three plants, capped ends, iron corners")
    m = Built("wall shelf")
    m.box((0, 14, 20), (32, 2, 12), wood("shelf board", 6))
    m.box((0.5, 16, 20.5), (31, 1, 1), wood("shelf lip"))
    brace = math.degrees(math.atan2(7, 7))
    for k, x in enumerate((4, 26)):
        m.box((x - 0.3, 4, 29.5), (2, 10, 2), wood(("shelf upright", k)))
        m.box((x, 12.2, 21), (2, 2, 9), wood(("shelf arm", k)))
        m.box((x, 8.5, 22), (2, 2, 9), wood(("shelf brace", k)), (brace, 0, 0))
        nail(m, (x + 0.5, 11, 29))
    written += m.write("log", "a plank shelf with a lip, on two braced brackets against the wall it was placed facing")
    m = Built("display stand")
    m.box((7, 0, 7), (18, 2, 18), stone("stand plinth"))
    m.box((8.5, 2, 8.5), (15, 2, 15), stone("stand foot"))
    m.box((11, 4, 11), (10, 9, 10), stone("stand shaft", ramp="tusk"))
    for k, (x, z) in enumerate(((10.5, 15), (20.5, 15), (15, 10.5), (15, 20.5))):  # the flutes' fillets
        m.box((x, 4.5, z), (1, 8, 2) if k < 2 else (2, 8, 1), stone(("stand fillet", k), ramp="tusk"))
    m.box((9.5, 13, 9.5), (13, 2, 13), stone("stand capital"))
    m.box((8.5, 15, 8.5), (15, 3, 15), stone("stand top"))
    written += m.write("stone", "a stone pedestal to show one thing on: a stepped plinth, a pale fluted shaft, a capital")
    m = Built("tool rack")
    for k, x in enumerate((2, 27)):
        for j, z in enumerate((5, 24)):
            m.box((x, 0, z), (3, 13, 3), wood(("rack leg", k, j)))
        m.box((x + 0.5, 3, 8), (2, 2, 16), wood(("rack stretcher", k)))
    m.box((5, 4, 14.5), (22, 2, 3), wood("rack rail"))
    m.box((1, 13, 4.5), (30, 2, 23), wood("rack board", 6))
    for j, z in enumerate((4.75, 25.25)):
        m.box((1.5, 15, z), (29, 1, 2), wood(("rack lip", j)))
    for x in (4, 28):
        for z in (6, 25):
            nail(m, (x, 14.4, z + 0.5))
    written += m.write("log", "a low rack: a board with a lip on four legs, stretchers between them, tools lie on it")
    m = Built("open crate")
    m.box((2, 0, 2), (28, 2, 28), wood("crate floor", 7))
    for k, z in enumerate((2, 28)):
        m.box((2, 2, z), (28, 14, 2), planked(("crate side", k), 5))
    for k, x in enumerate((2, 28)):
        m.box((x, 2, 4), (2, 14, 24), planked(("crate end", k), 5))
    for k, (x, z) in enumerate(((1.5, 1.5), (27.5, 1.5), (1.5, 27.5), (27.5, 27.5))):
        m.box((x, 0.5, z), (3, 16, 3), wood(("crate corner", k)))
    for x in (6, 16, 26):
        for y in (4, 9, 14):
            nail(m, (x, y, 1.4))
    written += m.write("log", "a crate of boards without a lid, corner posts, nailed: four things lie in it")
    return written


# --- family 4: signs and cloth. A sign's text is drawn by the game at its row's `sign` place; cloth hangs in parts
# that swing in the clip `sway`, which the game plays at the wind's pace (the state `wind`). ---

def cloth(seed, band=None, ramp="hare pale", dye="red petal", hem="", pleat=0, stripes=0):
    """Woven cloth: a fine over-and-under weave, lit from above; `band`: (from, to) rows down a side dyed; `hem`:
    the edges ("l", "r", "t", "b") a running stitch follows one pixel in; `pleat`: folds that many pixels apart,
    lit and shaded; `stripes`: dyed stripes that many pixels wide across x, the top faces too (an awning)."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.5 - 0.35 * ((x + y) % 2)
        striped = stripes and (x // stripes) % 2 == 0
        if face in ("top", "bottom"):
            return pc.R(dye if striped else ramp, (5.0 if face == "top" else 3.2) + n)
        t = 5.4 - 1.3 * y / max(1, h - 1) + n
        if pleat:
            t += 0.9 * math.sin(2 * math.pi * (x + 0.5) / pleat)
        stitch = (("l" in hem and x == 1) or ("r" in hem and x == w - 2)) and 1 <= y < h - 1 and y % 2 == 0
        stitch = stitch or (("t" in hem and y == 1) or ("b" in hem and y == h - 2)) and 1 <= x < w - 1 and x % 2 == 0
        if stitch:
            return pc.R(ramp if (band and band[0] <= y < band[1]) or striped else "cord", 2.6)
        if (band and band[0] <= y < band[1]) or striped:
            return pc.R(dye, t - 1.0)
        return pc.R(ramp, t + 0.5)
    return p


def board(seed):
    """A sign's board: two boards of pale birch edge to edge, the grain faint, a darker bevelled rim and a nail at
    each corner, so the ink the game writes on it reads."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x // 3, y) - 0.5) * 0.7 + (pc.rnd(seed, face, x, y) - 0.5) * 0.3
        ring = min(x, w - 1 - x, y, h - 1 - y)
        if face == "side" and ring == 1 and (x in (1, w - 2)) and (y in (1, h - 2)):
            return pc.R("wrought iron", 1.5)
        if ring == 0:
            return pc.R("deer pale", (3.2 if y == 0 else 2.0) + n)
        if face == "side" and h > 8 and y == h // 2:
            return pc.R("deer pale", 3.6 + n * 0.5)
        return pc.R("deer pale", 5.6 - 0.8 * y / max(1, h - 1) + n + (0.3 if y < h // 2 else -0.2))
    return p


def sway(parts, length=3.0):
    """The clip `sway` and the state `wind` that plays it: each of `parts` (name, axis 0..2, degrees, phase 0..1)
    swings as a sine about its pivot."""
    import math
    keys = []
    for name, axis, deg, phase in parts:
        for k in range(9):
            turn = [0.0, 0.0, 0.0]
            turn[axis] = round(deg * math.sin(2 * math.pi * (k / 8 - phase)), 2)
            keys.append(f'  {{ part = "{name}", t = {length * k / 8:.3f}, turn = {turn} }},')
    head = ["", "# cloth: it swings at the wind's pace (ADR 0419, family 4)", "[[clip]]", 'name = "sway"', f"length = {length:.1f}", "loop = true", "key = ["]
    return "\n".join(head + keys + ["]", "", "[[state]]", 'name = "wind"', 'clip = "sway"', ""])


class Cloth(Built):
    def write(self, colours, note, swings=()):
        files = super().write(colours, note)
        path = pc.OUT / f"{self.name}.toml"
        path.write_text(path.read_text(encoding="utf-8") + sway(swings), encoding="utf-8")
        return files


def signs_and_cloth():
    iron = lambda seed: metal(seed, None, "wrought iron")  # noqa: E731
    written = []
    m = Built("wooden sign")
    m.box((14.5, 0.5, 14.5), (3, 15, 3), wood("sign post"))
    m.box((13.5, 0, 13.5), (5, 2, 5), stone("sign post foot"))
    m.box((2, 15, 15), (28, 14, 2), board("sign board"))
    m.box((1.5, 29, 14.5), (29, 1, 3), wood("sign cap"))
    written += m.write("log", "a board of two birch planks on a post, a cap over it, written on both faces (the game draws its text)")
    m = Built("wall sign")
    m.box((2, 9, 30), (28, 14, 2), board("wall sign board"))
    for x in (4, 27):
        m.box((x, 22.5, 30.5), (1, 2, 1), iron(("wall sign hook", x)))
    written += m.write("log", "a board of two birch planks against the wall it was placed facing (the game draws its text)")
    m = Built("hanging sign")
    m.box((2, 6, 15), (28, 14, 2), board("hanging sign board"))
    for k, x in enumerate((6, 25)):
        m.box((x - 0.5, 19.5, 14.5), (2, 2, 3), iron(("sign eye", k)))
        m.box((x, 21.5, 15.5), (1, 10, 1), rope(("sign cord", k)))
    written += m.write("log", "a board hung from the block above on two cords through iron eyes, written on both faces")
    # a banner: a bar with turned ends on two brackets off the wall, the cloth in three lengths down from it, hemmed,
    # a band and a fringe of tassels
    m = Cloth("banner")
    m.box((4, 29, 23), (24, 2, 2), wood("banner bar"))
    for k, x in enumerate((2, 28)):
        m.box((x, 28.5, 22.5), (2, 3, 3), wood(("banner knob", k)))
    for k, x in enumerate((6, 24)):
        m.box((x, 29, 25), (2, 2, 7), wood(("banner bracket", k)))
    swings = []
    for k, y in enumerate((20, 11, 2)):
        m.part(f"cloth {k}", [4, (y + 9) / 4, 6], parent=f"cloth {k - 1}" if k else "body")
        m.box((6, y, 23.5), (20, 9, 1), cloth(("banner", k), (3, 7) if k == 1 else None, hem="lr" + ("t" if k == 0 else "b" if k == 2 else "")))
        if k == 2:
            for j, x in enumerate((7, 11, 15, 19, 23)):
                m.box((x + 0.5, 0, 23.25), (1, 2, 1), rope(("banner tassel", j), "red petal"))
        swings.append((f"cloth {k}", 0, 4 + 2 * k, 0.12 * k))
    written += m.write("sand", "a linen banner, hemmed, a red band and a red fringe, hung from a bar on the wall it was placed facing", swings)
    # a flag: a pole nearly two blocks tall with a ball on top, the cloth in three lengths out from its top
    m = Cloth("flag")
    m.box((14.5, 0.5, 14.5), (3, 60, 3), wood("flag pole"))
    m.box((13.5, 0, 13.5), (5, 2, 5), stone("flag foot"))
    m.box((14, 60, 14), (4, 3, 4), metal("flag ball", None, "gold nugget"))
    m.box((17.5, 57, 15.5), (1, 1, 1), rope("flag halyard"))
    swings = []
    for k in range(3):
        x = 17.5 + 8 * k
        m.part(f"cloth {k}", [x / 4, 13, 4], parent=f"cloth {k - 1}" if k else "body")
        m.box((x, 44, 15.5), (8, 14, 1), cloth(("flag", k), (5, 9), hem="tb" + ("r" if k == 2 else "")))
        swings.append((f"cloth {k}", 1, 9 + 5 * k, 0.15 * k))
    written += m.write("sand", "a pole nearly two blocks tall with a gilt ball, a hemmed linen flag, a red band across it", swings)
    # a curtain: four pleated lengths from a rod on rings; open, two bunches at the sides, tied
    m = Cloth("curtain")
    m.box((0, 29, 15), (32, 2, 2), wood("curtain rod"))
    swings = []
    for k in range(4):
        m.part(f"cloth {k}", [2 + 2 * k, 7.25, 4])
        m.box((8 * k, 0.5, 15.5), (8, 28, 1), cloth(("curtain", k), (24, 26), hem="b", pleat=4))
        m.box((8 * k + 3, 28.5, 14.5), (2, 3, 3), metal(("curtain ring", k), None, "bronze"))
        swings.append((f"cloth {k}", 0, 2.5, 0.2 * k))
    written += m.write("sand", "a pleated linen curtain on bronze rings on a rod, across the cell, a red band near its hem", swings)
    m = Cloth("open curtain")
    m.box((0, 29, 15), (32, 2, 2), wood("curtain rod open"))
    swings = []
    for k, x in enumerate((0, 27)):
        m.part(f"cloth {k}", [(x + 2.5) / 4, 7.25, 4])
        m.box((x, 0.5, 14.5), (5, 28, 3), cloth(("curtain bunch", k), (14, 16), pleat=2))
        m.box((x + 1.5, 28.5, 14), (2, 3, 4), metal(("curtain ring open", k), None, "bronze"))
        swings.append((f"cloth {k}", 0, 1.5, 0.5 * k))
    written += m.write("sand", "the curtain drawn open: a pleated bunch at each side, tied", swings)
    # an awning: striped cloth stepping down from the wall on a frame, a scalloped fringe at its front
    m = Cloth("awning")
    for k in range(4):
        m.box((0, 27 - 2 * k, 24 - 8 * k), (32, 2, 8), cloth(("awning", k), None, stripes=4))
    for k, x in enumerate((0, 30)):
        m.box((x, 18, 0), (2, 3, 2), wood(("awning stay", k)))
        m.box((x + 0.5, 20, 2), (1, 1, 30), metal(("awning arm", k), None, "wrought iron"), (-14, 0, 0))
    m.part("fringe", [4, 4.5, 0.25])
    m.box((2, 13, 0.25), (28, 5, 1), scallop("awning fringe"))
    written += m.write("sand", "a striped awning, red and linen, stepping down from the wall it was placed facing on iron arms, a scalloped fringe at its front", [("fringe", 0, 9, 0.0)])
    # bunting: a cord across the cell, five pennants on it in four dyes by turns
    m = Cloth("bunting")
    m.box((0, 29, 15.5), (32, 1, 1), rope("bunting cord"))
    swings = []
    dyes = ("red petal", "yellow petal", "indigo", "hare pale", "red petal")
    for k, x in enumerate((1, 7.5, 14, 20.5, 27)):
        m.part(f"cloth {k}", [(x + 2) / 4, 7.25, 4])
        m.box((x, 24, 15.75), (4, 5, 1), cloth(("pennant", k), (0, 5), dye=dyes[k], hem="t"))
        m.box((x + 1, 21, 15.75), (2, 3, 1), cloth(("pennant tip", k), (0, 3), dye=dyes[k]))
        swings.append((f"cloth {k}", 0, 12, 0.17 * k))
    written += m.write("sand", "a cord across the cell with five pennants in red, yellow, indigo and linen", swings)
    return written


def scallop(seed):
    """An awning's fringe: the stripes of its cloth, the foot cut into scallops."""
    inner = cloth(seed, None, stripes=4)

    def p(face, x, y, w, h):
        if face == "side" and y >= h - 2 and (x % 4 in (0, 3) if y == h - 1 else x % 4 == 0):
            return None
        return inner(face, x, y, w, h)
    return p


# --- family 5: light and furniture. A flame is the torch's small fire at a point, played while placed. ---

class Lit(Built):
    def write(self, colours, note, flames=()):
        files = super().write(colours, note)
        if flames:
            path = pc.OUT / f"{self.name}.toml"
            lines = ["", "# its flames (ADR 0050): the torch's small fire at each, while it stands placed"]
            for k, (x, y, z) in enumerate(flames):
                lines += ["[[point]]", f'name = "flame {k}"', 'part = "body"', f"at = [{x / 4}, {y / 4}, {z / 4}]", ""]
            effects = ", ".join('{ effect = "torch flame", point = "flame %d" }' % k for k in range(len(flames)))
            lines += ["[[state]]", 'name = "placed"', f"effects = [{effects}]", ""]
            path.write_text(path.read_text(encoding="utf-8") + "\n".join(lines), encoding="utf-8")
        return files


def plain(ramp, seed, tone=4.5):
    """One ramp, lit from above, a little noise."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.9
        return pc.R(ramp, {"top": tone + 1, "bottom": tone - 2}.get(face, tone - 1.2 * y / max(1, h - 1)) + n)
    return p


def glow(seed):
    """A lantern's lit panes: bright at the middle, an iron bar down each edge."""
    def p(face, x, y, w, h):
        if face in ("top", "bottom"):
            return pc.R("steel", 2)
        edge = min(x, w - 1 - x)
        return pc.R("steel", 2) if edge == 0 else pc.R("ember", 7 - 0.5 * edge % 2 - 2.0 * abs(y - h / 2) / h + (pc.rnd(seed, face, x, y) - 0.5))
    return p


def lantern_body(m, y, glass):
    iron = lambda seed: pc.metal(seed, None, "steel")
    m.box((11, y, 11), (10, 2, 10), iron(("lantern base", m.name)))
    m.box((12, y + 2, 12), (8, 9, 8), glass)
    m.box((11, y + 11, 11), (10, 2, 10), iron(("lantern cap", m.name)))
    m.box((14, y + 13, 14), (4, 1, 4), iron(("lantern top", m.name)))


def rug_paint(seed):
    """A woven rug: a red field, a pale border two pixels in, a pale diamond at its middle."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.8 - 0.4 * ((x + y) % 2)
        if face != "top":
            return pc.R("red petal", 2.5 + n)
        ring = min(x, w - 1 - x, y, h - 1 - y)
        diamond = abs(x - (w - 1) / 2) + abs(y - (h - 1) / 2)
        if ring in (2, 3) or 5 <= diamond < 7 or ring == 0 and (x + y) % 3 == 0:
            return pc.R("hare pale", 5 + n)
        return pc.R("red petal", (3.2 if diamond < 5 else 4.2) + n)
    return p


def light_and_furniture():
    wood = pc.wood
    iron = lambda seed: pc.metal(seed, None, "steel")
    written = []
    m = Lit("candle")
    m.box((12, 0, 12), (8, 1, 8), plain("fired clay", "candle dish"))
    m.box((14.5, 1, 14.5), (3, 7, 3), plain("tusk", "candle wax", 5.5))
    written += m.write("sand", "a tallow candle on a clay dish", [(16, 9, 16)])
    m = Built("lantern")
    lantern_body(m, 0, glow("lantern"))
    m.box((15, 14, 15), (2, 2, 2), iron("lantern ring"))
    written += m.write("hematite", "an iron lantern, its panes lit")
    m = Built("hanging lantern")
    lantern_body(m, 13, glow("hanging lantern"))
    m.box((15.5, 27, 15.5), (1, 5, 1), iron("lantern chain"))
    written += m.write("hematite", "an iron lantern hung from the block above on a chain")
    m = Lit("wall sconce")
    m.box((13, 9, 30), (6, 10, 2), iron("sconce plate"))
    m.box((15, 12, 23), (2, 2, 7), iron("sconce arm"))
    m.box((13.5, 14, 19.5), (5, 2, 5), iron("sconce cup"))
    m.box((15, 16, 21), (2, 7, 2), wood("sconce stick"))
    m.box((14.5, 23, 20.5), (3, 3, 3), plain("coal lump", "sconce head", 3))
    written += m.write("hematite", "a torch in an iron bracket on the wall it was placed facing", [(16, 27, 22)])
    m = Lit("brazier")
    for k, (x, z) in enumerate(((9, 9), (21, 9), (15, 21))):
        m.box((x, 0, z), (2, 10, 2), iron(("brazier leg", k)))
    m.box((8, 10, 8), (16, 2, 16), iron("brazier bowl"))
    for k, (at, size) in enumerate((((8, 12, 8), (16, 4, 2)), ((8, 12, 22), (16, 4, 2)), ((8, 12, 10), (2, 4, 12)), ((22, 12, 10), (2, 4, 12)))):
        m.box(at, size, iron(("brazier rim", k)))
    m.box((10, 12, 10), (12, 3, 12), plain("ember", "brazier coals", 5))
    written += m.write("hematite", "an iron bowl of burning coals on three legs", [(13, 16, 13), (19, 16, 19), (16, 16.5, 15)])
    m = Lit("chandelier")
    m.box((15.5, 24, 15.5), (1, 8, 1), iron("chandelier chain"))
    m.box((14, 20, 14), (4, 4, 4), iron("chandelier hub"))
    m.box((3, 21.5, 15), (26, 2, 2), iron("chandelier bar x"))
    m.box((15, 21.25, 3), (2, 2, 26), iron("chandelier bar z"))
    flames = []
    for k, (x, y, z) in enumerate(((3, 23.5, 14.5), (26, 23.5, 14.5), (14.5, 23.25, 3), (14.5, 23.25, 26))):
        m.box((x, y, z), (3, 4, 3), plain("tusk", ("chandelier candle", k), 5.5))
        flames.append((x + 1.5, y + 5, z + 1.5))
    written += m.write("hematite", "an iron cross of four candles hung from the block above", flames)
    m = Built("lamp post")
    m.box((12, 0, 12), (8, 3, 8), pc.stone("lamp post foot"))
    m.box((14.5, 3, 14.5), (3, 43, 3), wood("lamp post"))
    lantern_body(m, 46, glow("lamp post"))
    written += m.write("log", "a post nearly two blocks tall with a lit lantern on it")
    m = Lit("fireplace")
    for k, x in enumerate((2, 24)):
        m.box((x, 0, 8), (6, 22, 18), pc.stones(("fireplace pier", k)))
    m.box((8, 0, 22), (16, 22, 4), plain("coal lump", "fireplace back", 2))
    m.box((0, 22, 6), (32, 5, 20), pc.stones("fireplace mantel"))
    m.box((6, 27, 12), (20, 5, 14), pc.stones("fireplace breast"))
    m.box((8, 0, 8), (16, 1, 14), plain("coal lump", "fireplace floor", 2.5))
    m.box((10, 1, 12), (12, 3, 3), wood("fireplace log 0"))
    m.box((11, 1, 16.5), (10, 3, 3), plain("ember", "fireplace log 1", 4))
    written += m.write("stone", "a fieldstone hearth with a fire in it, its mouth toward the one who placed it", [(13, 5, 14), (19, 5, 15), (16, 5.5, 17)])
    m = Built("stool")
    m.box((8, 11, 8), (16, 3, 16), wood("stool seat", 6))
    for k, (x, z) in enumerate(((9, 9), (20, 9), (14.5, 20))):
        m.box((x, 0, z), (3, 11, 3), wood(("stool leg", k)))
    written += m.write("log", "a three-legged stool")
    m = Built("bench")
    m.box((1, 12, 9), (30, 3, 14), wood("bench seat", 7))
    for k, x in enumerate((3, 26)):
        m.box((x, 0, 10), (3, 12, 12), wood(("bench leg", k)))
    written += m.write("log", "a plank bench across the cell")
    m = Built("armchair")
    for k, (x, z) in enumerate(((5, 5), (24, 5), (5, 22), (24, 22))):
        m.box((x, 0, z), (3, 10, 3), wood(("armchair leg", k)))
    m.box((5, 10, 5), (22, 5, 20), plain("leather", "armchair seat", 4.5))
    m.box((5, 15, 24), (22, 15, 3), plain("leather", "armchair back", 4))
    for k, x in enumerate((3, 26)):
        m.box((x, 15, 5), (3, 6, 19), wood(("armchair arm", k)))
    written += m.write("log", "a leather armchair, its back to the wall it was placed facing")
    m = Built("bookshelf")
    for k, x in enumerate((0, 30)):
        m.box((x, 0, 4), (2, 32, 24), wood(("bookshelf side", k)))
    m.box((2, 0, 26), (28, 32, 2), wood("bookshelf back"))
    for k, (y, h) in enumerate(((0, 2), (10, 1), (20, 1), (30, 2))):
        m.box((2, y, 4), (28, h, 22), wood(("bookshelf shelf", k), 7))
    spines = ("red petal", "meadow green", "mandrill blue", "leather", "tusk")
    for row, y in enumerate((2, 11, 21)):
        x = 3
        while x < 27:
            w = 2 + int(pc.rnd("book w", row, x) * 3)
            w = min(w, 29 - x)
            h = 6 + int(pc.rnd("book h", row, x) * 3)
            m.box((x, y, 8), (w, h, 14), plain(spines[int(pc.rnd("book c", row, x) * len(spines))], ("book", row, x), 4))
            x += w
    written += m.write("log", "a plank case of three shelves of books, its back to the wall it was placed facing")
    m = Built("rug")
    m.box((1, 0, 1), (30, 1, 30), rug_paint("rug"))
    written += m.write("hematite", "a woven rug: a red field, a pale border and diamond")
    m = Built("side table")
    m.box((6, 13, 6), (20, 2, 20), wood("side table top", 6))
    for k, (x, z) in enumerate(((7, 7), (23, 7), (7, 23), (23, 23))):
        m.box((x, 0, z), (2, 13, 2), wood(("side table leg", k)))
    written += m.write("log", "a low small table")
    return written


# --- family 6: things the world moves, and factory dressing. The game plays a model's state `vane` at the wind's
# bearing, `wind` at the wind's pace, `over fire` while something burns under it, `placed` always. ---

NL = chr(10)


def clip(name, length, keys, events=()):
    """A looping clip: `keys` are (part, t, turn), `events` (t, sound)."""
    lines = ["", "[[clip]]", f'name = "{name}"', f"length = {length:.1f}", "loop = true", "key = ["]
    lines += [f'  {{ part = "{p}", t = {t:.3f}, turn = {[round(float(v), 2) for v in turn]} }},' for p, t, turn in keys] + ["]"]
    if events:
        lines.append("event = [" + ", ".join('{ t = %.2f, sound = "%s" }' % e for e in events) + "]")
    return NL.join(lines) + NL


def state(name, clip_name=None, effects=()):
    lines = ["", "[[state]]", f'name = "{name}"']
    if clip_name:
        lines.append(f'clip = "{clip_name}"')
    if effects:
        lines.append("effects = [" + ", ".join('{ effect = "%s", point = "%s" }' % e for e in effects) + "]")
    return NL.join(lines) + NL


def swing(parts, length, steps=8):
    """Keys of a sine swing: `parts` are (name, axis, degrees, phase 0..1)."""
    import math
    keys = []
    for name, axis, deg, phase in parts:
        for k in range(steps + 1):
            turn = [0.0, 0.0, 0.0]
            turn[axis] = deg * math.sin(2 * math.pi * (k / steps - phase))
            keys.append((name, length * k / steps, turn))
    return keys


class Moved(Built):
    def write(self, colours, note, more=""):
        files = super().write(colours, note)
        path = pc.OUT / f"{self.name}.toml"
        path.write_text(path.read_text(encoding="utf-8") + more, encoding="utf-8")
        return files


def bricks(seed, hole=0):
    """Fired bricks in courses, dark mortar; `hole`: the top's middle is a dark flue, that many pixels in."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.9
        if face in ("top", "bottom"):
            if hole and min(x, w - 1 - x, y, h - 1 - y) >= hole:
                return pc.R("coal lump", 1 + n * 0.3)
            return pc.R("fired clay", 4.5 + n)
        row = y // 4
        if y % 4 == 3 or (x + 4 * (row % 2)) % 8 == 7:
            return pc.R("pebble", 2 + n * 0.4)
        return pc.R("fired clay", 4.6 - 1.5 * y / max(1, h - 1) + n + (pc.rnd(seed, face, row, (x + 4 * (row % 2)) // 8) - 0.5) * 1.5)
    return p


def staves(seed):
    """A barrel's side: staves with an iron hoop near each end; its top the lid's boards."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x // 3, y) - 0.5) * 0.9
        if face in ("top", "bottom"):
            return pc.R("bench wood", (2.0 if min(x, w - 1 - x, y, h - 1 - y) == 0 else 4.4) + n)
        if y in (3, 4, h - 5, h - 4):
            return pc.R("steel", 3.5 + n * 0.5)
        return pc.R("bench wood", (2.6 if x % 4 == 3 else 4.6 - 1.6 * abs(y - h / 2) / h) + n)
    return p


def grate(seed):
    """An iron grate: bars every fourth pixel, the holes cut out."""
    def p(face, x, y, w, h):
        if face in ("top", "bottom") and min(x, w - 1 - x, y, h - 1 - y) > 1 and x % 4 not in (0, 1) and y % 4 not in (0, 1):
            return None
        return pc.R("steel", 3.5 + (pc.rnd(seed, face, x, y) - 0.5) * 1.2 + (1 if face == "top" else 0))
    return p


def stripes(seed):
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.6
        if min(x, w - 1 - x, y, h - 1 - y) == 0:
            return pc.R("steel", 2.5 + n)
        return pc.R("yellow petal", 5 + n) if (x + y) // 4 % 2 == 0 else pc.R("coal lump", 1.5 + n)
    return p


def dial(seed, marks):
    """A pale face with dark marks round its edge (a clock's, a gauge's, a sundial's hours)."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.5
        ring = min(x, w - 1 - x, y, h - 1 - y)
        if ring == 0:
            return pc.R("copper nugget", 3 + n)
        if ring == 1 and (x + y) % marks == 0:
            return pc.R("coal lump", 1.5)
        return pc.R("tusk", 5.5 + n)
    return p


def world_moved():
    wood = pc.wood
    iron = lambda seed: pc.metal(seed, None, "steel")
    copper = lambda seed: pc.metal(seed)
    written = []
    # a weathervane: a post and a fixed cross, the arrow on it turned into the wind
    m = Moved("weathervane")
    m.box((15, 0, 15), (2, 19, 2), iron("vane post"))
    m.box((7, 13, 15.5), (18, 1, 1), iron("vane cross x"))
    m.box((15.5, 13.25, 7), (1, 1, 18), iron("vane cross z"))
    m.part("vane", [4, 5, 4])
    m.box((15.5, 20, 4), (1, 2, 24), copper("vane shaft"))
    m.box((14.5, 19.5, 26), (3, 3, 3), copper("vane head"))
    m.box((15.75, 18, 2), (1, 6, 7), copper("vane tail"))
    m.box((15.25, 19, 15.25), (2, 1, 2), copper("vane hub"))
    keys = [("vane", k, [0, 90 * k, 0]) for k in range(5)]
    written += m.write("copper", "an iron post with a copper arrow that turns into the wind", clip("turn", 4.0, keys) + state("vane", "turn"))
    # wind chimes: five tubes under a disc, each swinging; two ring a turn of the clip
    m = Moved("wind chimes")
    m.box((15.5, 29, 15.5), (1, 3, 1), pc.rock("cord", "chime cord"))
    m.box((11, 28, 11), (10, 1, 10), wood("chime disc"))
    parts = []
    for k, (x, z, length) in enumerate(((12, 12, 10), (19, 12, 13), (12, 19, 15), (19, 19, 12), (15.5, 15.5, 17))):
        m.part(f"tube {k}", [(x + 0.5) / 4, 7, (z + 0.5) / 4])
        m.box((x, 28 - length, z), (1, length, 1), copper(("chime tube", k)))
        parts.append((f"tube {k}", 0 if k % 2 else 2, 7 + k, 0.19 * k))
    written += m.write("copper", "five copper tubes hung under a wooden disc from the block above", clip("sway", 8.0, swing(parts, 8.0, 16), ((1.3, "chime.ring"), (5.1, "chime.ring"), (5.6, "chime.ring"))) + state("wind", "sway"))
    # a sundial: the sun's own shadow of its gnomon tells the hour
    m = Built("sundial")
    m.box((10, 0, 10), (12, 10, 12), pc.stone("sundial foot"))
    m.box((6, 10, 6), (20, 2, 20), dial("sundial plate", 4))
    for k in range(3):
        m.box((15.5, 12 + 3 * k, 10 + 4 * k), (1, 3, 12 - 4 * k), copper(("gnomon", k)))
    written += m.write("stone", "a stone dial with a copper gnomon: the sun's shadow tells the hour")
    m = Built("chimney")
    m.box((4, 0, 4), (24, 32, 24), bricks("chimney", 4))
    written += m.write("stone", "a brick stack with its flue")
    m = Moved("chimney cap")
    m.box((4, 0, 4), (24, 4, 24), bricks("chimney cap collar", 4))
    for k, (x, z) in enumerate(((6, 6), (24, 6), (6, 24), (24, 24))):
        m.box((x, 4, z), (2, 6, 2), pc.stone(("cap post", k)))
    m.box((3, 10, 3), (26, 2, 26), pc.stone("cap slab"))
    more = NL.join(["", "# where its smoke rises (ADR 0050)", "[[point]]", 'name = "flue"', 'part = "body"', "at = [4.0, 1.75, 4.0]", ""]) + state("over fire", None, (("smoke", "flue"),))
    written += m.write("stone", "a stone slab on four posts over a brick collar: it smokes while a fire burns under it", more)
    # a vent fan in a frame on the wall, its blades turning
    m = Moved("vent fan")
    for k, (at, size) in enumerate((((4, 26, 26), (24, 2, 6)), ((4, 4, 26), (24, 2, 6)), ((4, 6, 26), (2, 20, 6)), ((26, 6, 26), (2, 20, 6)))):
        m.box(at, size, iron(("fan frame", k)))
    m.box((6, 6, 31), (20, 20, 1), plain("coal lump", "fan back", 1.5))
    m.part("fan", [4, 4, 7.25])
    m.box((14.5, 14.5, 27.5), (3, 3, 3), iron("fan hub"))
    m.box((7, 15, 28.5), (18, 2, 1), iron("fan blade x"))
    m.box((15, 7, 28.75), (2, 18, 1), iron("fan blade y"))
    keys = [("fan", 0.3 * k, [0, 0, 90 * k]) for k in range(5)]
    written += m.write("hematite", "an iron fan in a frame on the wall it was placed facing, turning", clip("spin", 1.2, keys) + state("placed", "spin"))
    # a gauge on the wall, its needle trembling
    m = Moved("gauge")
    m.box((15, 3, 29.5), (2, 7, 2), copper("gauge pipe"))
    m.box((10, 10, 29), (12, 12, 3), dial("gauge face", 3))
    m.part("needle", [4, 4, 7.1])
    m.box((15.5, 16, 28.5), (1, 5, 1), plain("red petal", "gauge needle", 4))
    keys = [("needle", t, [0, 0, a]) for t, a in ((0, 20), (0.4, 26), (0.9, 17), (1.5, 24), (2.1, 14), (2.6, 23), (3.0, 20))]
    written += m.write("copper", "a copper gauge on the wall it was placed facing, its needle trembling", clip("tremble", 3.0, keys) + state("placed", "tremble"))
    m = Built("barrel")
    m.box((6, 0, 6), (20, 28, 20), staves("barrel"))
    written += m.write("log", "an oak barrel with two iron hoops")
    m = Built("catwalk")
    m.box((0, 29, 0), (32, 3, 32), grate("catwalk"))
    written += m.write("hematite", "an iron grate to walk on, at the top of its cell")
    m = Built("hazard plate")
    m.box((4, 8, 31), (24, 16, 1), stripes("hazard plate"))
    written += m.write("hematite", "a plate of yellow and black stripes on the wall it was placed facing")
    # a pendulum clock: a tall case against the wall, the pendulum swinging in front, a tick each way
    m = Moved("pendulum clock")
    m.box((9, 0, 23), (14, 32, 8), wood("clock case"))
    m.box((11, 21, 22), (10, 9, 1), dial("clock face", 3))
    m.part("pendulum", [4, 5, 5.375])
    m.box((15.5, 8, 21.5), (1, 12, 1), copper("pendulum rod"))
    m.box((14.5, 5, 21.25), (3, 3, 1), copper("pendulum bob"))
    written += m.write("log", "a tall oak clock against the wall it was placed facing, its pendulum swinging", clip("swing", 2.0, swing([("pendulum", 2, 11, 0.0)], 2.0), ((0.5, "clock.tick"), (1.5, "clock.tick"))) + state("placed", "swing"))
    return written


def family_1():
    wood_ = wood
    written = wooden_fence() + wattle_fence() + palisade() + stone_wall()
    written += railing("copper", "copper nugget", "copper") + railing("iron", "wrought iron", "hematite")
    written += gate("wooden gate", wood_, wood_, wood_, "a double plank gate hung between two stiles", lambda seed: metal(seed, None, "wrought iron"))
    written += gate("wattle gate", stick, stick, stick, "a double gate of sticks, bound with cord", rope)
    written += hatch("wooden trapdoor", lambda seed: wood_(seed, 8), lambda seed: metal(seed, None, "wrought iron"), "log", "a plank trapdoor, iron bands and a ring")
    written += hatch("iron hatch", tread, lambda seed: metal(seed, "y+", "steel"), "hematite", "an iron hatch, steel ribs and a ring")
    return written + iron_ladder()


FAMILIES = {"1": family_1, "2": lambda: iron_door() + door() + sliding_door() + glass_pane() + wooden_window() + wooden_shutter() + iron_bars(),
            "3": lambda: holders(), "4": lambda: signs_and_cloth(), "5": lambda: light_and_furniture(), "6": lambda: world_moved()}


def make(which=None):
    return [f for k, fam in FAMILIES.items() if not which or k in which for f in fam()]


if __name__ == "__main__":
    files = make(sys.argv[1:])
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
