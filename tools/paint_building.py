#!/usr/bin/env python3
"""Make the building and decorating models (ADR 0419): data/models/<name>.toml as painted boxes and <name>.png their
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


def iron_door():
    iron = lambda seed: pc.metal(seed, None, "wrought iron")  # noqa: E731
    steel = lambda seed: pc.metal(seed, "y+", "steel")  # noqa: E731
    low = [((0, 0, 0), (32, 32, 3), iron("door plate")), ((1, 5, 3), (30, 2, 1), steel("door band 0")), ((1, 25, 3), (30, 2, 1), steel("door band 1")), ((25, 28, 3), (3, 3, 2), steel("door handle"))]
    top = [((0, 0, 0), (9, 32, 3), iron("door left")), ((23, 0, 0), (9, 32, 3), iron("door right")), ((9, 0, 0), (14, 10, 3), iron("door sill")), ((9, 24, 0), (14, 8, 3), iron("door head")),
           ((1, 4, 3), (30, 2, 1), steel("door band 2")), ((1, 27, 3), (30, 2, 1), steel("door band 3"))] + [((11 + 4 * k, 10, 1), (1, 14, 1), steel(("door bar", k))) for k in range(3)]
    written = []
    for half, boxes in (("", low), (" top", top)):
        for swung in (False, True):
            m = Built(("open " if swung else "") + "iron door" + half)
            for at, size, paint in boxes:
                (x, y, z), (sx, sy, sz) = at, size
                m.box((z, y, x) if swung else at, (sz, sy, sx) if swung else size, paint)
            written += m.write("hematite", "an iron door, banded in steel" + (", its top half: a barred window" if half else "") + (", swung open" if swung else ""))
    return written


def sliding_door():
    """Two screens of paper in a lattice of sticks, on two tracks across the cell's middle; open, both stand at -x."""
    written = []
    for half in ("", " top"):
        for slid in (False, True):
            m = Built(("open " if slid else "") + "sliding door" + half)
            for k, z in enumerate((14, 17)):
                x = 0 if slid or k == 0 else 16
                m.box((x + 0.5, 0.5, z + 0.25), (15, 31, 1), pc.rock("tusk", ("screen", k), 1.0))
                for j, dx in enumerate((0, 15)):
                    m.box((x + dx, 0, z), (1, 32, 1), pc.wood(("screen stile", k, j)))
                for j, y in enumerate((0, 10, 21, 31)):
                    m.box((x + 1, y, z), (14, 1, 1), pc.wood(("screen rail", k, j)))
                m.box((x + 7.5, 1, z - 0.1), (1, 30, 1), pc.wood(("screen bar", k)))
            written += m.write("log", "a sliding door: two paper screens in a lattice of sticks" + (", slid open" if slid else ""))
    return written


def glass_pane():
    m = Built("glass pane")
    m.box((0, 0, 15.5), (32, 32, 1), glass("pane"))
    return m.write("sand", "a pane of glass across its cell, clear but for its rim and a glint")


def wooden_window():
    wood = pc.wood
    frame = [((0, 0, 14), (3, 32, 4), wood("window stile 0")), ((29, 0, 14), (3, 32, 4), wood("window stile 1")), ((3, 0, 14), (26, 3, 4), wood("window sill")), ((3, 29, 14), (26, 3, 4), wood("window head"))]
    leaf = [((3, 3, 15), (13, 2, 2), wood("casement foot")), ((3, 27, 15), (13, 2, 2), wood("casement head")), ((14, 5, 15), (2, 22, 2), wood("casement stile")),
            ((3.5, 15, 15.25), (10, 1, 1), wood("casement bar")), ((3, 5, 15.6), (11, 22, 1), glass("casement"))]
    return leaves("wooden window", frame, leaf, (3, 18), "log", "a window: two glazed casements in a plank frame")


def wooden_shutter():
    wood = pc.wood
    frame = [((0, 0, 14.5), (2, 32, 3), wood("shutter post 0")), ((30, 0, 14.5), (2, 32, 3), wood("shutter post 1"))]
    leaf = [((2, 1, 15.5), (14, 30, 1), wood("shutter board", 5))] + [((2.5, y, 15), (13, 2, 2), wood(("shutter slat", y))) for y in (3, 8, 13, 18, 23, 28)]
    return leaves("wooden shutter", frame, leaf, (2, 17.5), "log", "a pair of slatted shutters between two posts")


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

def holders():
    wood, clay, soil = pc.wood, (lambda seed: pc.rock("fired clay", seed)), (lambda seed: pc.rock("broadleaf bark", seed))
    stone = pc.stone
    written = []
    m = Built("flower pot")
    m.box((11, 0, 11), (10, 3, 10), clay("pot foot"))
    m.box((10, 3, 10), (12, 7, 12), clay("pot belly"))
    m.box((9, 10, 9), (14, 2, 14), clay("pot rim"))
    m.box((10.5, 11.25, 10.5), (11, 1, 11), soil("pot soil"))
    written += m.write("stone", "a pot of fired clay, soil in it")
    m = Built("planter")
    m.box((2, 0.5, 9), (28, 9, 14), wood("planter box"))
    for k, x in enumerate((1, 29)):
        m.box((x, 0, 8), (2, 10, 16), wood(("planter end", k)))
    m.box((3, 8.75, 10), (26, 1, 12), soil("planter soil"))
    written += m.write("log", "a plank trough of soil for three plants")
    m = Built("wall shelf")
    m.box((0, 14, 20), (32, 2, 12), wood("shelf board", 6))
    for k, x in enumerate((4, 26)):
        m.box((x, 8, 26), (2, 6, 6), wood(("shelf bracket", k)))
        m.box((x, 12, 21), (2, 2, 5), wood(("shelf arm", k)))
    written += m.write("log", "a plank shelf on two brackets, against the wall it was placed facing")
    m = Built("display stand")
    m.box((8, 0, 8), (16, 3, 16), stone("stand foot"))
    m.box((11, 3, 11), (10, 12, 10), stone("stand shaft"))
    m.box((9, 15, 9), (14, 3, 14), stone("stand top"))
    written += m.write("stone", "a stone pedestal to show one thing on")
    m = Built("tool rack")
    for k, x in enumerate((2, 27)):
        for j, z in enumerate((5, 24)):
            m.box((x, 0, z), (3, 13, 3), wood(("rack leg", k, j)))
    m.box((1, 13, 4.5), (30, 2, 23), wood("rack board", 6))
    for j, z in enumerate((4.75, 25.25)):
        m.box((1.5, 15, z), (29, 1, 2), wood(("rack lip", j)))
    written += m.write("log", "a low rack: a board with a lip on four legs, tools lie on it")
    m = Built("open crate")
    m.box((2, 0, 2), (28, 2, 28), wood("crate floor", 7))
    for k, z in enumerate((2, 28)):
        m.box((2, 2, z), (28, 14, 2), wood(("crate side", k), 5))
    for k, x in enumerate((2, 28)):
        m.box((x, 2, 4), (2, 14, 24), wood(("crate end", k), 5))
    written += m.write("log", "a plank crate without a lid: four things lie in it")
    return written


# --- family 4: signs and cloth. A sign's text is drawn by the game at its row's `sign` place; cloth hangs in parts
# that swing in the clip `sway`, which the game plays at the wind's pace (the state `wind`). ---

def cloth(seed, band=None):
    """Undyed linen: a fine weave, lit from above; `band`: (from, to) rows down a side face dyed red."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.8 - 0.5 * ((x + y) % 2)
        if face in ("top", "bottom"):
            return pc.R("hare pale", 5.0 + n)
        t = 5.4 - 1.4 * y / max(1, h - 1) + n
        if band and band[0] <= y < band[1]:
            return pc.R("red petal", t - 1.2)
        return pc.R("hare pale", t + 0.6)
    return p


def board(seed):
    """A sign's board: pale birch, a darker rim, so the ink the game writes on it reads."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x // 3, y) - 0.5) * 0.9
        rim = min(x, w - 1 - x, y, h - 1 - y) == 0
        return pc.R("deer pale", (2.5 if rim else 5.6 - 0.8 * y / max(1, h - 1)) + n)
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
    wood, cord = pc.wood, (lambda seed: pc.rock("cord", seed))
    written = []
    m = Built("wooden sign")
    m.box((14.5, 0, 14.5), (3, 15, 3), wood("sign post"))
    m.box((2, 15, 15), (28, 14, 2), board("sign board"))
    written += m.write("log", "a board on a post, written on both faces (the game draws its text)")
    m = Built("wall sign")
    m.box((2, 9, 30), (28, 14, 2), board("wall sign board"))
    written += m.write("log", "a board against the wall it was placed facing (the game draws its text)")
    m = Built("hanging sign")
    m.box((2, 6, 15), (28, 14, 2), board("hanging sign board"))
    for k, x in enumerate((6, 25)):
        m.box((x, 20, 15.5), (1, 12, 1), cord(("sign cord", k)))
    written += m.write("log", "a board hung from the block above on two cords, written on both faces")
    # a banner: a bar on two brackets off the wall, the cloth in three lengths down from it
    m = Cloth("banner")
    m.box((4, 29, 23), (24, 2, 2), wood("banner bar"))
    for k, x in enumerate((6, 24)):
        m.box((x, 29, 25), (2, 2, 7), wood(("banner bracket", k)))
    swings = []
    for k, y in enumerate((20, 11, 2)):
        m.part(f"cloth {k}", [4, (y + 9) / 4, 6], parent=f"cloth {k - 1}" if k else "body")
        m.box((6, y, 23.5), (20, 9, 1), cloth(("banner", k), (3, 7) if k == 1 else None))
        swings.append((f"cloth {k}", 0, 4 + 2 * k, 0.12 * k))
    written += m.write("sand", "a linen banner with a red band, hung from a bar on the wall it was placed facing", swings)
    # a flag: a pole nearly two blocks tall, the cloth in three lengths out from its top
    m = Cloth("flag")
    m.box((14.5, 0, 14.5), (3, 60, 3), wood("flag pole"))
    m.box((14, 60, 14), (4, 2, 4), wood("flag knob"))
    swings = []
    for k in range(3):
        x = 17.5 + 8 * k
        m.part(f"cloth {k}", [x / 4, 13, 4], parent=f"cloth {k - 1}" if k else "body")
        m.box((x, 44, 15.5), (8, 14, 1), cloth(("flag", k), (5, 9)))
        swings.append((f"cloth {k}", 1, 9 + 5 * k, 0.15 * k))
    written += m.write("sand", "a pole nearly two blocks tall with a linen flag, a red band across it", swings)
    # a curtain: four lengths from a rod; open, two bunches at the sides
    m = Cloth("curtain")
    m.box((0, 29, 15), (32, 2, 2), wood("curtain rod"))
    swings = []
    for k in range(4):
        m.part(f"cloth {k}", [2 + 2 * k, 7.25, 4])
        m.box((8 * k, 0.5, 15.5), (8, 28, 1), cloth(("curtain", k)))
        swings.append((f"cloth {k}", 0, 2.5, 0.2 * k))
    written += m.write("sand", "a linen curtain on a rod, across the cell", swings)
    m = Cloth("open curtain")
    m.box((0, 29, 15), (32, 2, 2), wood("curtain rod open"))
    swings = []
    for k, x in enumerate((0, 27)):
        m.part(f"cloth {k}", [(x + 2.5) / 4, 7.25, 4])
        m.box((x, 0.5, 14.5), (5, 28, 3), cloth(("curtain bunch", k), (14, 16)))
        swings.append((f"cloth {k}", 0, 1.5, 0.5 * k))
    written += m.write("sand", "the curtain drawn open: a bunch at each side, tied", swings)
    # an awning: cloth stepping down from the wall, a fringe at its front
    m = Cloth("awning")
    for k in range(4):
        m.box((0, 27 - 2 * k, 24 - 8 * k), (32, 2, 8), cloth(("awning", k), None))
    for k, x in enumerate((0, 30)):
        m.box((x, 18, 0), (2, 3, 2), wood(("awning stay", k)))
    m.part("fringe", [4, 4.5, 0.25])
    m.box((2, 13, 0.25), (28, 5, 1), cloth("awning fringe", (2, 5)))
    written += m.write("sand", "a linen awning stepping down from the wall it was placed facing, a red-edged fringe at its front", [("fringe", 0, 9, 0.0)])
    # bunting: a cord across the cell, five pennants on it, red and plain by turns
    m = Cloth("bunting")
    m.box((0, 29, 15.5), (32, 1, 1), cord("bunting cord"))
    swings = []
    for k, x in enumerate((1, 7.5, 14, 20.5, 27)):
        m.part(f"cloth {k}", [(x + 2) / 4, 7.25, 4])
        m.box((x, 24, 15.75), (4, 5, 1), cloth(("pennant", k), (0, 5) if k % 2 == 0 else None))
        m.box((x + 1, 21, 15.75), (2, 3, 1), cloth(("pennant tip", k), (0, 3) if k % 2 == 0 else None))
        swings.append((f"cloth {k}", 0, 12, 0.17 * k))
    written += m.write("sand", "a cord across the cell with five linen pennants, red and plain by turns", swings)
    return written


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


def make():
    wood, twig = pc.wood, lambda seed: pc.rock("twig", seed)  # noqa: E731
    iron = lambda seed: pc.metal(seed, None, "wrought iron")  # noqa: E731
    written = wooden_fence() + wattle_fence() + palisade() + stone_wall()
    written += railing("copper", "copper nugget", "copper") + railing("iron", "wrought iron", "hematite")
    written += gate("wooden gate", wood, wood, wood, "a double plank gate hung between two stiles")
    written += gate("wattle gate", twig, twig, lambda seed: pc.rock("cord", seed), "a double gate of sticks, bound with cord")
    written += hatch("wooden trapdoor", lambda seed: wood(seed, 8), lambda seed: pc.metal(seed, None, "wrought iron"), "log", "a plank trapdoor, iron bands and a ring")
    written += hatch("iron hatch", iron, lambda seed: pc.metal(seed, "y+", "steel"), "hematite", "an iron hatch, steel ribs and a ring")
    written += iron_ladder()
    return written + iron_door() + sliding_door() + glass_pane() + wooden_window() + wooden_shutter() + iron_bars() + holders() + signs_and_cloth() + light_and_furniture() + world_moved()


if __name__ == "__main__":
    files = make()
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
