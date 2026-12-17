#!/usr/bin/env python3
"""Make the first clutter models (ADR 0082): data/models/<name>.toml as painted boxes and <name>.png their painting,
at 32 pixels a metre, from data/palette.toml's colours only (ADR 0081). Every file goes on data/drafts.txt.

    python -I tools/paint_clutter.py

(The buckets are tools/paint_buckets.py's, the wild crops, the flowers and the flint tools/paint_crops_flint.py's.)

The style: clear shapes (the developer, 2026-11-12), in the flora's rich eight-tone ramps (2026-11-13): dark at the
root and in shade, lit at the tips and on top, no painted outlines (real shadow does that). A model sits
in its cell with its corner at 0 (x and z 0..32 px, y up from the ground), roughly centred, as the mesher turns it
about the cell's middle. A plane is a box with no thickness on one axis; its painting has empty pixels.
"""
import math
import hashlib
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data"
OUT = DATA / "models"
sys.path.insert(0, str(ROOT / "tools"))
from paint_textures import MEADOW, Palette, rich_rgb, to8  # noqa: E402  the flora's ramps, one source

RED = [tuple(v / 255 for v in q) for q in [(70, 8, 14), (110, 14, 20), (150, 22, 24), (185, 30, 30), (215, 48, 40),
                                          (235, 80, 60), (245, 120, 95), (255, 185, 160)]]
RAMPS = {  # rich ramps, eight tones dark to light, shared with tools/paint_textures.py where the name is the same
    "meadow green": MEADOW, "fern": rich_rgb(104, 0.9, -0.04), "berry bush": rich_rgb(104, 0.85, -0.06),
    "berry": RED, "mushroom cap": RED, "mushroom stem": rich_rgb(40, 0.3, 0.22),
    "red petal": rich_rgb(2, 0.85, 0.08), "yellow petal": rich_rgb(50, 0.95, 0.15),
    "fallen leaves": rich_rgb(30, 0.85, 0.02), "twig": rich_rgb(28, 0.45, 0.0), "leather": rich_rgb(22, 0.5, -0.08), "cord": rich_rgb(40, 0.38, 0.12), "reed": rich_rgb(45, 0.45, 0.1),
    "meat": [tuple(v / 255 for v in q) for q in [(58, 10, 14), (92, 16, 22), (126, 26, 30), (156, 38, 40), (182, 54, 52), (204, 80, 72), (224, 114, 100), (240, 158, 144)]], "fat": rich_rgb(30, 0.25, 0.3), "water": rich_rgb(205, 0.6, 0.02),
    "pebble": rich_rgb(210, 0.08, 0.08), "flint": rich_rgb(225, 0.18, -0.02),
    "flint cortex": rich_rgb(42, 0.22, 0.24),
}
# ore samples (ADR draft-ore-samples-and-prospecting): a lump of each, in its mineral's colour; the block it looks
# like as an item
SAMPLES = [("copper nugget", "copper"), ("tin pebble", "cassiterite"), ("iron pebble", "hematite"), ("coal lump", "coal"), ("lead pebble", "galena"), ("gold nugget", "gold quartz"), ("pitchblende pebble", "pitchblende")]
# simple farming (ADR ????): the crops' leaves, tubers, roots and flowers
RAMPS.update({"potato leaf": rich_rgb(108, 0.7, -0.05), "carrot leaf": rich_rgb(88, 0.8, 0.0), "potato skin": rich_rgb(34, 0.42, 0.06),
              "carrot root": rich_rgb(24, 1.0, 0.1), "dead leaf": rich_rgb(36, 0.4, -0.02), "white petal": rich_rgb(60, 0.2, 0.34),
              "potato flower": rich_rgb(280, 0.35, 0.22)})
RAMPS.update({"raw clay": rich_rgb(28, 0.16, 0.04), "fired clay": rich_rgb(32, 0.24, 0.2), "ember": rich_rgb(18, 1.0, 0.1), "verdigris": rich_rgb(165, 0.5, 0.1), "bench wood": rich_rgb(30, 0.5, 0.06), "bronze": rich_rgb(31, 0.8, 0.06), "tin": rich_rgb(212, 0.06, 0.2), "copper nugget": rich_rgb(22, 0.75, 0.04), "native copper": rich_rgb(20, 1.0, 0.18), "tin pebble": rich_rgb(25, 0.3, -0.12), "iron pebble": rich_rgb(8, 0.8, 0.02), "coal lump": rich_rgb(220, 0.06, -0.08), "lead pebble": rich_rgb(212, 0.24, 0.08), "malachite": rich_rgb(178, 0.7, 0.14), "glint": rich_rgb(48, 0.2, 0.45), "gold nugget": rich_rgb(46, 0.95, 0.08), "pitchblende pebble": rich_rgb(35, 0.15, -0.04), "wrought iron": rich_rgb(215, 0.08, -0.04), "steel": rich_rgb(205, 0.1, 0.12), "brick": rich_rgb(12, 0.42, -0.06), "hide leather": rich_rgb(14, 0.38, -0.16)})

# the saplings (one a tree, data/blocks.toml): a ramp each from its leaves' green
def _saplings():
    import colorsys
    import tomllib
    rows = tomllib.loads((DATA / "blocks.toml").read_text(encoding="utf-8"))["block"]
    out = []
    for r in (r for r in rows if r["name"].endswith(" sapling")):
        h, l, sat = colorsys.rgb_to_hls(*r["colour"])
        RAMPS[r["name"]] = rich_rgb(h * 360, min(1.0, sat * 1.1), (l - 0.25) * 0.4)
        out.append(r["name"])
    return out


SAPLINGS = _saplings()


def ramps():
    pal = Palette(DATA / "palette.toml")
    for base, tones in RAMPS.items():
        for i, c in enumerate(tones):
            if not pal.rgb(f"{base} r{i + 1}"):
                pal.add(f"{base} r{i + 1}", to8(np.asarray(c, float)), f"{base} rich")
    if pal.added:
        pal.save()
    return {r["name"]: r["rgb"] for r in pal.rows}


PAL = ramps()


def rgb(name):
    if isinstance(name, tuple):  # a pixel of another painting
        return name + (255,)
    h = PAL[name]
    return (int(h[1:3], 16), int(h[3:5], 16), int(h[5:7], 16), 255)


def rnd(*k):
    return int.from_bytes(hashlib.blake2b(repr(k).encode(), digest_size=4).digest(), "little") / 2**32


class Model:
    """Boxes laid out in one painting, shelf by shelf."""

    def __init__(self, name, w=64):
        self.name, self.w = name, w
        self.boxes, self.cells, self.shared = [], {}, {}
        self.x = self.y = self.row = 0

    def box(self, at, size, paint, turn=(0, 0, 0), share=None, sides=None):
        """`share`: boxes of one key and size use one net of the painting (painted by the first). `sides`: a paint
        for a face by its direction ("+x", "-x", "top", "bottom", "+z", "-z"), the others as `paint`: a hollow
        thing's inside darker than its outside."""
        if share in self.shared:
            assert self.shared[share][1] == tuple(size), share
            self.boxes.append((at, size, turn, self.shared[share][0]))
            return
        sx, sy, sz = size
        nw, nh = 2 * (sx + sz), sz + sy
        if self.x + nw > self.w:
            self.x, self.y, self.row = 0, self.y + self.row, 0
        u, v = self.x, self.y
        if share is not None:
            self.shared[share] = ((u, v), tuple(size))
        self.x += nw
        self.row = max(self.row, nh)
        self.boxes.append((at, size, turn, (u, v)))
        # the net (crates/engine/src/models.rs `Bx::rects`): +x, -x, +y, -y, +z, -z; a plane uses its positive face's
        rects = [(u + sz + sx, v + sz, sz, sy, "side"), (u, v + sz, sz, sy, "side"), (u + sz, v, sx, sz, "top"), (u + sz + sx, v, sx, sz, "bottom"), (u + sz, v + sz, sx, sy, "side"), (u + 2 * sz + sx, v + sz, sx, sy, "side")]
        thin = [a for a in range(3) if size[a] == 0]
        dirs = ("+x", "-x", "top", "bottom", "+z", "-z")
        for k, (x0, y0, w, h, face) in enumerate(rects):
            if thin and k != 2 * thin[0]:
                continue
            p = sides.get(dirs[k], paint) if sides else paint
            for y in range(h):
                for x in range(w):
                    c = p(face, x, y, w, h)
                    if c:
                        self.cells[(x0 + x, y0 + y)] = rgb(c)

    def write(self, colours, note, item=None):
        h = max(1, self.y + self.row)
        img = Image.new("RGBA", (self.w, h), (0, 0, 0, 0))
        for (x, y), c in self.cells.items():
            img.putpixel((x, y), c)
        img.save(OUT / f"{self.name}.png")
        lines = [f"# A draft {self.name.split('.')[0]} (Claude's, listed in data/drafts.txt): clutter, ADR 0082. Painted",
                 f"# boxes at 32 px a metre ({note}); made by tools/{Path(sys.argv[0]).name}.",
                 f"colours = [\"{colours}\"]"] + ([f"item = {item}"] if item else []) + ["", "[[part]]", "name = \"body\"", "box = [1, 1, 1]", "voxels = \".\""]
        for at, size, turn, uv in self.boxes:
            lines += ["", "[[part.boxes]]", f"at = [{', '.join(str(float(a)) for a in at)}]", f"size = [{', '.join(map(str, size))}]"]
            if any(turn):
                lines.append(f"turn = [{', '.join(str(float(t)) for t in turn)}]")
            lines.append(f"uv = [{uv[0]}, {uv[1]}]")
        (OUT / f"{self.name}.toml").write_text("\n".join(lines) + "\n", encoding="utf-8")
        return [f"data/models/{self.name}.toml", f"data/models/{self.name}.png"]


def R(base, t):
    """Tone t (0 dark .. 7 light, clamped) of a rich ramp `base`."""
    return f"{base} r{min(7, max(0, int(round(t)))) + 1}"


def rock(ramp, seed, lift=0.0):
    """A stone or a stick: the top lit, the sides from shade at the ground to light at their top, soft noise, a few
    glints and pits; the bottom in shade, not black (real shadow darkens it)."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 1.6
        if face == "top":
            t = 5.2 - 1.2 * (x + y) / max(1, w + h) + n
        elif face == "bottom":
            t = 2 + n * 0.5
        else:
            t = 2.4 + 2.6 * (1 - y / max(1, h - 1)) + n
        r = rnd(seed, face, x, y, "g")
        t = 7 if r < 0.05 and face != "bottom" else (t - 2 if r > 0.95 else t)
        return R(ramp, t + lift)
    return p


def haft(seed, grip=0.45, wrap="leather"):
    """A tool's stick: straight grain along it (each column its own tone, a lit column on the left), the end grain
    darker, and a grip wound round its lower `grip` share in `wrap`, diagonal turns with a dark line between."""
    def p(face, x, y, w, h):
        if face in ("top", "bottom"):
            return R("twig", 1.6 + rnd(seed, face, x, y))
        if y >= h * (1 - grip) and y < h - 1:
            band = (x + y) % 3
            return R(wrap, (2.4 if band == 0 else 3.8 + 0.6 * (band == 1)) + (rnd(seed, "w", x, y) - 0.5) * 0.6)
        t = 3.4 + 1.2 * (x == 0) - 0.8 * (x == w - 1) + (rnd(seed, "col", face, x) - 0.5) * 1.2
        if rnd(seed, face, x, y, "knot") > 0.96:
            t -= 1.6
        return R("twig", t)
    return p


def stone(seed, ramp="pebble", moss=0.0):
    """A worn stone (repainted 2026-11-16): the top lit and paler toward its middle, the sides from light under the
    top to shade at the ground and darker at their corners, so stacked boxes read as one round stone; fine grain,
    a few pale crystals and dark pits, one hairline crack across the top; `moss`: the share of the top's far edge
    grown over."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 1.1
        r = rnd(seed, face, x, y, "g")
        if face == "bottom":
            return R(ramp, 1.5 + n * 0.4)
        rim = min(x, w - 1 - x) == 0
        if face == "top":
            if moss and y <= 1 and rnd(seed, "moss", x // 2, y) < moss:
                return R("meadow green", 2.5 + 2 * rnd(seed, "m", x, y))
            if x == w // 2 + (y // 2) % 2 and y < 0.7 * h and w > 4:
                return R(ramp, 1.5)
            t = 5.4 - (1.0 if rim or min(y, h - 1 - y) == 0 else 0) + n
        else:
            t = 4.6 - 2.6 * y / max(1, h - 1) - (0.8 if rim else 0) + n
        return R(ramp, 7 if r < 0.04 else t - 2 if r > 0.95 else t)
    return p


def flint(seed):
    """A flint shard (ADR 0097): a dark glassy grey-black face flaked in shallow ripples with a glint, a pale chalky
    cortex on one long edge of the top and the upper half of the sides; calm, so it reads on grass and on gravel."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.8
        if face == "bottom":
            return R("flint", 1)
        if face == "top":
            if y >= h - 1 or (y >= h - 2 and rnd(seed, "c", x) < 0.5):  # the cortex rind along the far edge
                return R("flint cortex", 5 + n)
            ripple = (x + 2 * y) % 4 == 0  # conchoidal ripples, a shade lighter
            glint = x == w // 2 and y == 1
            return R("flint", 6 if glint else (3 if ripple else 2) + n)
        if y < h // 2:  # sides: the cortex above, the glassy core below
            return R("flint cortex", 4 + n)
        return R("flint", 1.5 + n)
    return p


def axe(seed, top, cortex=False):
    """A knapped hand axe's flaked face (ADR 0110), `top` pixels under its point: dark flint, a pale ridge up the
    middle, flake scars curving away from it, the cut edge catching the light; `cortex`: the chalk rind on the butt."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y + top) - 0.5) * 0.8
        if cortex and (y >= 1 or rnd(seed, "c", x) < 0.5):
            return R("flint cortex", 4.5 + n)
        if face != "side":
            return R("flint", 2 + n)
        mid = abs(x - w // 2)
        t = 4.5 if x in (0, w - 1) else 5 if mid == 0 else 3.5 if (mid + y + top) % 3 == 0 else 2.2
        return R("flint", t + n)
    return p


def bush(leaf, berry, seed):
    """A low bush plane: leaves in soft clumps lit from the top left, berries with a glint; no outline."""
    def p(face, x, y, w, h):
        dx, dy = (x + 0.5 - w / 2) / (w / 2), (h - y - 0.5) / h
        if dx * dx + (dy - 0.45) ** 2 / 0.3 > 0.55 - (rnd(seed, x, y, "e") - 0.5) * 0.15:
            return None
        if rnd(seed, x // 2, y // 2, "b") < 0.12 and (x + y) % 2 == 0:
            return R(berry, 6 if rnd(seed, x, y, "g") < 0.3 else 4)
        clump = rnd(seed, x // 3, y // 3)
        return R(leaf, 2 + 2.5 * dy - 1.2 * dx + clump * 2.5 + (rnd(seed, x, y) - 0.5))
    return p


def berry(seed):
    """A ripe berry: round in its shading, lit at the top left with a glint, dark at its foot."""
    def p(face, x, y, w, h):
        dx, dy = (x + 0.5 - w / 2) / (w / 2), (y + 0.5 - h / 2) / (h / 2)
        if face == "bottom":
            return R("berry", 1.5)
        if (x, y) == (1, 1) and face != "top":
            return R("berry", 7)
        return R("berry", (5.2 if face == "top" else 4.2) - 1.3 * dx - 1.1 * dy + (rnd(seed, face, x, y) - 0.5) * 0.6)
    return p


def leaf(ramp, seed):
    """A fallen leaf: lit toward its top-left rim, a vein down the middle in shade."""
    def p(face, x, y, w, h):
        dx, dy = (x + 0.5 - w / 2) / (w / 2), (y + 0.5 - h / 2) / (h / 2)
        if dx * dx + dy * dy > 1.0:
            return None
        if abs(dx) < 0.2:
            return R(ramp, 2.5)
        return R(ramp, 4.5 - 1.5 * (dx + dy) + (rnd(seed, x, y) - 0.5))
    return p


def cap(ramp, spots, seed):
    """A mushroom cap: lit on top with pale spots, its rim in shade, the gills under it the stem's pale shade."""
    def p(face, x, y, w, h):
        if face == "bottom":
            return R(spots, 3 + ((x + y) % 2))
        if face == "top":
            if rnd(seed, x, y, "s") < 0.12:
                return R(spots, 7)
            d = abs(x + 0.5 - w / 2) / (w / 2) + abs(y + 0.5 - h / 2) / (h / 2)
            return R(ramp, 6.5 - 2.5 * d + (rnd(seed, x, y) - 0.5))
        return R(ramp, 4 - 2 * y / max(1, h - 1))
    return p


def spotted(base, ramp, share, tone=5):
    """`base`'s painting with a share of its pixels (never the bottom's) stained in `ramp`: verdigris on native
    copper, the yellow crust on pitchblende."""
    def make(seed):
        b = base(seed)
        def p(face, x, y, w, h):
            if face != "bottom" and rnd(seed, face, x // 2, y // 2, "stain") < share:
                return R(ramp, tone + (rnd(seed, face, x, y) - 0.5) * 2)
            return b(face, x, y, w, h)
        return p
    return make


def crystal(ramp, dim=0.0):
    """Flat crystal faces: each face one calm tone (the top brightest, the sides stepping darker round the box), its
    upper and left edge a line of light, no noise: galena's cut look, and with `dim` tones off cassiterite's dark one."""
    def make(seed):
        def p(face, x, y, w, h):
            if face == "bottom":
                return R(ramp, 1 - dim)
            if face == "top":
                return R(ramp, 7 - dim / 2 if x == 0 or y == 0 else 5.5 - dim)
            base = 2.5 + 2 * rnd(seed, "face", w, h)
            return R(ramp, 6.5 - dim / 2 if y == 0 or x == 0 else base - dim - 1.2 * y / max(1, h - 1))
        return p
    return make


def glossy(ramp):
    """Dull black with a hard shine: dark all over, thin diagonal streaks of light where a broken face catches
    the sun (coal, pitchblende)."""
    def make(seed):
        def p(face, x, y, w, h):
            n = (rnd(seed, face, x, y) - 0.5) * 0.8
            if face == "bottom":
                return R(ramp, 0.5)
            k = int(rnd(seed, face, "k") * 5)
            return R(ramp, 6.5 if (x + y + k) % 6 == 0 and rnd(seed, face, x, y, "s") < 0.7 else (2.4 if face == "top" else 1.4) + n)
        return p
    return make


def banded(ramp, other):
    """Wavy beds of two rocks, a few pixels each (banded iron: red hematite and grey chert)."""
    def make(seed):
        def p(face, x, y, w, h):
            n = (rnd(seed, face, x, y) - 0.5) * 1.2
            bed = (y + (x + int(3 * rnd(seed, face))) // 4) % 4
            lit = 5 if face == "top" else 2 if face == "bottom" else 4.2 - 1.8 * y / max(1, h - 1)
            return R(other if bed == 0 else ramp, lit + (1 if bed == 2 else 0) + n)
        return p
    return make


def glinted(base, share=0.05):
    """`base`'s painting with a few lone pixels of near white on its upper faces: a metal or crystal face catching
    the sun, so a sample shows on the ground from standing height (ADR 0242)."""
    def make(seed):
        b = base(seed)
        def p(face, x, y, w, h):
            if face != "bottom" and rnd(seed, face, x, y, "glint") < share:
                return R("glint", 7.5)
            return b(face, x, y, w, h)
        return p
    return make


def lump(name, lift=0.0):
    return lambda seed: rock(name, seed, lift)


# How much larger the samples are drawn than their boxes below (ADR 0242).
SAMPLE_GROW = 1.5
# The ore samples (ADR 0138), each to be told from the others at a glance on the ground and in a slot: its boxes
# (x, y, z, sx, sy, sz, turn, painting) and a note for its file.
ORE = {
    "copper nugget": ([(11, 0, 12, 8, 3, 7, (0, 25, 5), glinted(spotted(lump("native copper"), "malachite", 0.14))),
                       (13, 2, 14, 5, 3, 4, (0, 60, 0), glinted(spotted(lump("native copper", 0.8), "malachite", 0.1))),
                       (17, 1, 11, 4, 3, 3, (0, 10, 8), glinted(lump("native copper", 1.2)))], "knobbly native copper, malachite green where it weathered, bright where it shows"),
    "tin pebble": ([(12, 0, 12, 8, 3, 8, (0, 20, 0), glinted(crystal("tin pebble", 2.5), 0.04)), (13, 3, 13, 6, 2, 6, (0, 20, 0), glinted(crystal("tin pebble", 2.5), 0.04)),
                    (14, 5, 14, 4, 2, 4, (0, 20, 0), glinted(crystal("tin pebble", 2.5), 0.04)), (15, 7, 15, 2, 1, 2, (0, 20, 0), glinted(crystal("tin pebble", 2.5), 0.04))], "a squat dark crystal stepping to a point"),
    "iron pebble": ([(11, 0, 12, 10, 3, 8, (0, 15, 0), banded("iron pebble", "pebble")), (12, 3, 13, 8, 2, 6, (0, 15, 0), banded("iron pebble", "pebble"))], "a rounded stone in red and grey beds"),
    "coal lump": ([(11, 0, 11, 9, 5, 8, (0, 30, 4), glossy("coal lump")), (15, 4, 13, 5, 3, 5, (6, 55, 0), glossy("coal lump"))], "a blocky black lump with a hard shine"),
    "lead pebble": ([(11, 0, 13, 6, 6, 6, (0, 10, 0), glinted(crystal("lead pebble"), 0.03)), (16, 0, 10, 5, 5, 5, (0, 35, 0), glinted(crystal("lead pebble"), 0.03)),
                     (14, 5, 13, 4, 4, 4, (0, 50, 0), glinted(crystal("lead pebble"), 0.03))], "silver cubes grown into each other"),
    "gold nugget": ([(13, 0, 13, 6, 3, 5, (0, 30, 6), glinted(lump("gold nugget", 1.5), 0.1)), (15, 2, 14, 3, 2, 3, (0, 70, 0), glinted(lump("gold nugget", 2.2), 0.1))], "a small bright nugget"),
    "pitchblende pebble": ([(11, 0, 12, 8, 4, 7, (0, 25, 0), spotted(glossy("pitchblende pebble"), "yellow petal", 0.22, 6)),
                            (13, 3, 13, 5, 3, 4, (0, 40, 0), spotted(glossy("pitchblende pebble"), "yellow petal", 0.22, 6)),
                            (17, 2, 15, 3, 3, 3, (0, 0, 0), glossy("pitchblende pebble"))], "black rounded lumps with a yellow crust"),
}


def metal(seed, edge=None, ramp="copper nugget", span=None):
    """Cast copper (ADR 0139): warm and calm, lit from the top left with one bright streak down each side face, the
    bottom rows in shade, a rare pit from the mould; `edge`: "x+", "x-" or "y+", the side whose last pixels are a
    worked edge and catch the light (a blade, a pick's point); `span`: (rows above this box, the head's height), so
    boxes stacked into one head share one shade from top to bottom instead of banding (2026-11-26)."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.7
        if face == "top":
            return R(ramp, 5.6 + n)
        if face == "bottom":
            return R(ramp, 1.8 + n * 0.5)
        off, hh = span or (0, h)
        t = 4.8 - 2.0 * (off + y) / max(1, hh - 1) - 0.6 * x / max(1, w - 1) + n * 0.6
        if w > 2 and x == max(1, w // 4):  # the streak
            t += 1.4
        if (edge == "x+" and x >= w - 1) or (edge == "x-" and x == 0) or (edge == "y+" and y == 0) or (edge == "y-" and y >= h - 1):
            t = 6.6 + n
        if rnd(seed, face, x, y, "pit") > 0.988:
            t -= 2
        return R(ramp, t)
    return p


# The copper age's things (ADR 0139), each standing as the hand holds it, its face to +z (the eye in hand): the
# head's boxes (x, y, z, sx, sy, sz, edge), the handle's height (a stick 2 px thick up the middle; 0 for none) and
# the size of its cell as an item, metres. A head alone is its tool's head set down on the ground.
COPPER = {  # reshaped 2026-11-26 (the developer: "improve tool looks"): a socket or collar where the stick meets the head
    "pick": ([(14, 22, 14.5, 4, 6, 3, None), (9, 23, 15, 5, 3, 2, None), (18, 23, 15, 5, 3, 2, None),
              (6, 22, 15, 3, 3, 2, None), (23, 22, 15, 3, 3, 2, None), (4, 21, 15, 2, 2, 2, None),
              (26, 21, 15, 2, 2, 2, None), (3, 20, 15.5, 1, 2, 1, "x-"), (28, 20, 15.5, 1, 2, 1, "x+")], 26, 0.9),
    "axe": ([(11, 21, 15, 3, 4, 2, None), (14, 20, 14.5, 5, 6, 3, None), (19, 20, 15, 3, 6, 2, None),
             (22, 18, 15, 2, 10, 2, None), (24, 17, 15, 1, 12, 2, "x+")], 25, 0.9),  # the stick ends inside the socket
    "shovel": ([(14, 15, 14.5, 4, 4, 3, None), (10, 19, 15.5, 12, 7, 1, None), (11, 26, 15.5, 10, 2, 1, None),
                (13, 28, 15.5, 6, 1, 1, "y+")], 17, 0.9),
    "knife": ([(13, 7, 14.5, 6, 1, 3, None), (14, 8, 15.5, 4, 8, 1, "x+"), (14.5, 16, 15.5, 3, 3, 1, "x+"),
               (15, 19, 15.5, 2, 2, 1, "y+")], 7, 0.5),
    "hammer": ([(14, 19, 14.5, 4, 2, 3, None), (11, 21, 14, 10, 5, 4, None), (9, 20.5, 13.5, 2, 6, 5, "x-"),
                (21, 20.5, 13.5, 2, 6, 5, "x+")], 25, 0.9),
    # simple farming (ADR ????): a socket at the stick's top, a neck out to +x and a broad blade hanging from it
    "hoe": ([(14, 24, 14.5, 4, 4, 3, None), (18, 25, 15, 4, 2, 2, None), (21, 17, 15.5, 7, 9, 1, "y-")], 26, 0.9),
}
HEADS = {"pick": "copper pick head", "axe": "copper axe head", "shovel": "copper shovel head", "knife": "copper knife blade", "hammer": "copper hammer head", "hoe": "copper hoe head"}


def cast(metal_name="copper", ramp="copper nugget", look="copper"):
    """A metal's five tools, their heads and its ingot, in `ramp` (copper, ADR 0139; bronze as copper's shapes)."""
    written = []
    for kind, (boxes, handle, cell) in COPPER.items():
        low, top = min(b[1] for b in boxes), max(b[1] + b[4] for b in boxes)
        for name, shaft, drop, size in [(f"{metal_name} {kind}", handle, 0, cell), (HEADS[kind].replace("copper", metal_name), 0, low, 0.45)]:
            m = Model(name)
            if shaft:
                m.box((15, 0, 15), (2, shaft, 2), haft((name, "shaft")))
            for k, (x, y, z, sx, sy, sz, edge) in enumerate(boxes):
                m.box((x, y - drop, z), (sx, sy, sz), metal((kind, k), edge, ramp, (top - y - sy, top - low)))
            written += m.write(look, f"cast {metal_name}{', on a stick' if shaft else ', the head alone'}", item=size)
    return written + ingot(metal_name, ramp, look)


def forged(name, ramp):
    """Iron's and steel's six tools and their ingot (ADR 0284, 0402): copper's shapes in grey. Forged at the workbench, not
    cast, so no heads alone; the items' `look` stays hematite (2026-11-28: drawn as a hematite cube till now)."""
    written = []
    for kind, (boxes, shaft, cell) in COPPER.items():
        low, top = min(b[1] for b in boxes), max(b[1] + b[4] for b in boxes)
        m = Model(f"{name} {kind}")
        m.box((15, 0, 15), (2, shaft, 2), haft((f"iron {kind}", "shaft")))
        for k, (x, y, z, sx, sy, sz, edge) in enumerate(boxes):
            m.box((x, y, z), (sx, sy, sz), metal((kind, k), edge, ramp, (top - y - sy, top - low)))
        written += m.write("hematite", f"forged {name}, on a stick", item=cell)
    return written + ingot(name, ramp, "hematite")


def fire_kit():
    """Fire lighting's and charcoal's items (ADR 0283, 0284), without a model till 2026-11-28 and so drawn as
    nothing in hand or in a pile: tinder, the bow drill and charcoal."""
    written = []
    m = Model("tinder")
    m.box((10, 0, 10), (12, 3, 12), weave("tinder", "reed"))
    m.box((12, 3, 12), (8, 2, 8), weave("tinder top", "reed"))
    written += m.write("grass", "a dry nest of fibre", item=0.4)
    m = Model("bow drill")
    m.box((6, 0, 12), (20, 2, 7), wood("hearth board"))
    m.box((15, 2, 15), (2, 16, 2), rock("twig", "spindle"))
    m.box((4, 10, 14), (24, 2, 2), rock("twig", "bow"), (0, 0, 8))
    m.box((5, 8, 15.5), (22, 1, 1), cord("bow cord"))
    written += m.write("log", "a hearth board, a spindle and a corded bow", item=0.6)
    m = Model("charcoal")
    m.box((9, 0, 12), (14, 5, 6), rock("coal lump", "charcoal"), (0, 20, 0))
    m.box((12, 5, 13), (9, 4, 5), rock("coal lump", "charcoal top"), (0, 50, 0))
    written += m.write("coal", "two charred sticks of wood, black and dull", item=0.4)
    return written + flint_and_steel()


def flint_and_steel():
    """The flint and steel (the developer, 2026-12-09): a C of forged steel, its back the striking bar, and a flint
    lying against it; one strike lights a fire."""
    m = Model("flint and steel")
    m.box((7, 0, 14), (18, 2, 3), metal("striker bar", None, "steel"))
    m.box((7, 0.2, 11), (3, 2, 3), metal("striker end", None, "steel"))
    m.box((22, 0.2, 11), (3, 2, 3), metal("striker end 2", None, "steel"))
    m.box((11, 0, 7), (9, 4, 6), flint("striking flint"), (0, 15, 0))
    return m.write("hematite", "a C of steel and a flint beside it", item=0.5)


def ingot(metal_name, ramp, look):
    m = Model(f"{metal_name} ingot")
    m.box((10, 0, 13), (12, 4, 6), metal("ingot", None, ramp))
    m.box((11, 4, 14), (10, 1, 4), metal("ingot top", None, ramp))
    return m.write(look, "a cast bar, narrower on top", item=0.4)


def electric_kit():
    """[draft] Electric steps 2 and 6: refined copper, a cathode sheet plated pure (a thin square plate, its two lifting loops), and
    the multimeter, an iron case with a round dial behind glass and two leads."""
    copper, steel = (lambda seed, ramp=r: metal(seed, None, ramp) for r in ("copper nugget", "steel"))
    m = Model("refined copper")
    m.box((8, 0, 9), (16, 2, 14), copper("sheet"))
    for k, x in enumerate([10, 19]):
        m.box((x, 2, 21), (3, 1, 2), copper(("loop", k)))
    written = m.write("copper", "a cathode sheet of refined copper, two lifting loops", item=0.4)

    def dial(face, x, y, w, h):
        dx, dy = x - (w - 1) / 2, (h - 1) / 2 - y
        if abs(dx + 0.6 * dy) < 0.7 and 0 <= dy <= 4:  # the needle
            return R("ember", 4)
        if dy < -2.5:  # the range scale under the dial
            return R("coal lump", 2 + (x % 2))
        return R("fat", 6.5) if math.hypot(dx, dy) < 4.6 else R("wrought iron", 2)
    m = Model("multimeter")
    m.box((10, 0, 13), (12, 16, 5), steel("case"), sides={"+z": dial})
    m.box((11, 16, 14), (2, 2, 2), copper("post +"))
    m.box((19, 16, 14), (2, 2, 2), steel("post -"))
    m.box((11.5, 18, 14.5), (1, 6, 1), lambda face, x, y, w, h: R("ember", 3))
    m.box((19.5, 18, 14.5), (1, 6, 1), lambda face, x, y, w, h: R("coal lump", 2))
    return written + m.write("hematite", "an iron case, a round dial over a scale, two leads", item=0.4)


def plate(metal_name, ramp, look):
    """A trip hammer's plate (ADR 0399): an ingot beaten wide and thin, its corners knocked off."""
    m = Model(f"{metal_name} plate")
    m.box((7, 0, 10), (18, 1, 12), metal("plate", None, ramp))
    m.box((8, 0.1, 9), (16, 1, 14), metal("plate long", None, ramp))
    return m.write(look, "a beaten plate, its corners off", item=0.4)


def steel_steps():
    """The steps to steel and the drill's bit (ADR 0475): coke, grey lumps dull as pumice; a rivet, a round head on a short shank; boiler
    plate, a steel plate with a row of rivet heads down each side; the drill bit, a steel shank to a cross of four cutting edges."""
    written = []
    m = Model("coke")
    m.box((8, 0, 11), (9, 5, 8), rock("coal lump", "coke"), (0, 25, 0))
    m.box((16, 0, 14), (8, 6, 7), rock("coal lump", "coke 2"), (0, 60, 0))
    written += m.write("coal", "two lumps of coke, grey and dull", item=0.4)
    m = Model("iron rivet")
    m.box((14, 0, 14), (4, 6, 4), metal("shank", None, "wrought iron"))
    m.box((12, 6, 12), (8, 2, 8), metal("head", None, "wrought iron"))
    written += m.write("hematite", "a rivet, its round head on a short shank", item=0.3)
    m = Model("boiler plate")
    m.box((7, 0, 9), (18, 1, 14), metal("plate", None, "steel"))
    for k in range(4):
        for x in (8, 22):
            m.box((x, 1, 10 + 3 * k), (2, 1, 2), metal("rivet", None, "wrought iron"), share="rivet")
    written += m.write("iron", "a steel plate, a row of rivets down each side", item=0.4)
    m = Model("steel drill bit")
    m.box((15, 0, 15), (2, 20, 2), metal("shank", None, "steel"))
    m.box((12, 20, 15), (8, 4, 2), metal("edge", None, "steel"))
    # the cross bar in two halves either side of the first: boxes that cross would share their top and bottom faces
    m.box((15, 20, 12), (2, 4, 3), metal("edge 2", None, "steel"))
    m.box((15, 20, 17), (2, 4, 3), metal("edge 3", None, "steel"))
    written += m.write("iron", "a steel shank to a cross of cutting edges", item=0.5)
    return written


def wire():
    """A wire drawer's coil (ADR 0399): a ring of bright windings lying flat, tied in two places."""
    def wound(face, x, y, w, h):
        return R("copper nugget", (5.4 if face == "top" else 4.4) - 1.6 * (y % 2) + 0.4 * rnd("wound", face, x, y))
    m = Model("copper wire")
    for k in range(8):
        a = math.radians(45 * k)
        m.box((16 + 7 * math.sin(a) - 3.5, 0.05 * (k % 2), 16 + 7 * math.cos(a) - 2), (7, 4, 4), wound, (0, 45 * k, 0), share=f"wound {k % 2}")
    for k, x in enumerate([6.5, 20.5]):
        m.box((x, 0, 15), (5, 5, 2), metal(("tie", k), None, "wrought iron"))
    return m.write("copper", "a coil of copper wire, tied twice", item=0.5)


def tube(m, x, z, y, key, sealed, s=1.0):
    """A glass tube standing on its foot at (x, z), `y` up: a filament between its plate and the glass; `sealed`, its glass closed in a silver tip
    and its filament alight."""
    def glass(face, px, py, w, h):
        if face in ("top", "bottom"):
            return R("tin", 6.4)
        return R("glint", 7) if px == 1 and py < h - 2 else R("tin", 6.2) if px in (0, w - 1) or py in (0, h - 1) else None
    a, b = round(8 * s), round(13 * s)
    m.box((x - a / 2 + 0.5, y, z - a / 2 + 0.5), (a - 1, max(1, round(3 * s)), a - 1), metal((key, "foot"), None, "wrought iron"), share=f"{key} foot")
    y += max(1, round(3 * s)) - 0.1
    m.box((x - a / 2, y, z - a / 2), (a, b, a), glass, share=f"{key} glass")
    inner = max(1, round(2 * s))
    m.box((x - inner / 2 - 0.5 * s, y + 1, z - inner / 2), (inner, b - 3, inner), lambda f, px, py, w, h: R("ember", 5.4 if sealed else 2.0), share=f"{key} filament")
    m.box((x - 2.4 * s, y + 2, z - 1.5 * s), (1, b - 5, round(3 * s)), metal((key, "plate"), None, "wrought iron"), share=f"{key} plate")
    if sealed:
        m.box((x - a / 4, y + b - 0.2, z - a / 4), (a // 2, max(1, round(2 * s)), a // 2), metal((key, "tip"), None, "tin"), share=f"{key} tip")
    else:
        m.box((x - 1, y + b - 0.2, z - 1), (2, 5, 2), lambda f, px, py, w, h: R("tin", 6.5 if f != "top" else 1.0), share=f"{key} neck")


def circuitry():
    """To the first circuit (ADR 0402): solder on its spool, a tube before and after the vacuum pump, and the circuit they make on a plank."""
    m = Model("solder")
    def wound(face, x, y, w, h):
        return R("tin", (5.4 if y % 2 else 3.6) + 0.4 * rnd("solder", face, x, y))
    for k in range(2):
        m.box((11, 2, 11), (10, 8, 10), wound, (0, 45 * k, 0), share="solder")
        for n, y in enumerate([0.1, 9.9]):
            m.box((9 + 0.02 * k, y + 0.05 * k, 9), (14, 2, 14), wood("spool"), (0, 45 * k, 0), share="spool")
    m.box((20.5, 5, 15), (7, 1, 1), metal("solder end", None, "tin"), (0, 0, 14))
    written = m.write("cassiterite", "grey wire on a wooden spool", item=0.45)
    for name, sealed, note in [("open tube", False, "a glass bulb with a filament, its neck open"), ("vacuum tube", True, "a glass bulb closed in silver, its filament alight")]:
        m = Model(name)
        tube(m, 16, 16, 2, "tube", sealed)
        for k, (x, z) in enumerate([(13.5, 13.5), (17.5, 13.5), (13.5, 17.5), (17.5, 17.5)]):
            m.box((x, 0, z), (1, 2, 1), metal(("pin", k), None, "copper nugget"))
        written += m.write("snow", note, item=0.45)
    m = Model("circuit", 128)
    m.box((3, 0, 6), (26, 2, 20), wood("board", 7))
    wire = lambda k: metal(("trace", k), None, "native copper")
    for k, (x, z, w, d) in enumerate([(5, 8, 22, 1), (5, 23, 22, 1), (5, 9, 1, 14), (26, 9, 1, 14), (15.5, 9, 1, 14), (9, 19, 14, 1)]):
        m.box((x, 1.8 + 0.03 * k, z), (w, 1, d), wire(k))
    for k, (x, z) in enumerate([(4.5, 7.5), (25.5, 7.5), (4.5, 22.5), (25.5, 22.5), (15, 18.5), (15, 7.5)]):
        m.box((x, 1.9, z), (2, 2, 2), metal("blob", None, "tin"), share="blob")
    for k, x in enumerate([10, 21.5]):
        tube(m, x, 13.5, 1.9, "small", True, 0.75)
    # a coil lying between the wires
    m.box((10, 2.2, 20.2), (12, 2, 2), lambda f, x, y, w, h: R("copper nugget", 5.6 if x % 2 else 3.2))
    written += m.write("log", "two tubes on a plank, copper wires soldered between them", item=0.6)
    return written


def clay(seed, inside=None):
    """Hand-built fired clay (the crucible, ADR 0141): coils laid round and smoothed, so a darker line every few
    rows, wavering; paler and drier toward the top, soot under the rim, a crack or two; the top face the rim's
    lit flat."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.9
        if face == "top":  # `inside`: the painting of what lies in the pot, seen between the rim's boxes
            return inside(face, x, y, w, h) if inside else R("fired clay", 5.6 + n)
        if face == "bottom":
            return R("fired clay", 1.5)
        t = 4.6 - 2.0 * y / max(1, h - 1) + n
        if (y + (x // 5 + int(2 * rnd(seed, face))) % 2) % 4 == 3:  # a coil's seam
            t -= 1.3
        if y <= 1 and h > 6:  # soot the fire left under the rim
            t -= 2.2 - y
        if w > 8 and x == int(w * (0.3 + 0.4 * rnd(seed, face, "crack"))) + (y // 3) % 2 and y < h * 0.55:
            t = 1.0
        return R("fired clay", t)
    return p


def coals(seed):
    """A bed of charcoal seen from above: black lumps with the fire glowing in the gaps between them."""
    def p(face, x, y, w, h):
        if face != "top":
            return R("coal lump", 2)
        lump = rnd(seed, x // 3, y // 3)
        gap = x % 3 == 0 or y % 3 == 0
        if gap or lump < 0.25:
            return R("ember", 4.5 + 3 * rnd(seed, x, y))
        return R("coal lump", 1.5 + 2 * rnd(seed, x, y, "c"))
    return p


def molten(seed):
    """Molten copper in the pot's mouth seen from above: a dark rim of slag, the metal bright and swirling."""
    def p(face, x, y, w, h):
        edge = min(x, y, w - 1 - x, h - 1 - y)
        if edge < 1:
            return R("coal lump", 1.5)
        swirl = (x * 2 + y * 3 + int(4 * rnd(seed, x // 3, y // 3))) % 7
        return R("ember", 5 + (2 if swirl == 0 else 0) + 1.5 * rnd(seed, x, y) - (1.5 if edge == 1 else 0))
    return p


def hole(seed):
    return lambda face, x, y, w, h: R("coal lump", 0.5) if face == "side" else R("fired clay", 2)


def crucible(raw=False):
    """The crucible as an item and a block's model (ADR 0324, was a furnace of its own, ADR 0141): a round clay pot,
    empty, carried, set down or set in a campfire; `raw` the same pot in wet clay, not yet fired. (2026-12-01, the
    developer: "make crucible look even better") six courses, a narrow foot, a full belly, a shoulder, a neck and a
    flared rim, eight-sided from three crossed boxes a course (the tops and bottoms of one course's boxes a quarter
    pixel apart, as two faces on one plane flicker; no side on another's plane: the widths are chosen so); two lugs
    to lift it by, the pouring lip over the rim at the front (-z), its mouth dark."""
    m = Model("raw crucible" if raw else "crucible", w=256)
    wall = (lambda seed: wet(seed)) if raw else (lambda seed: clay(seed))
    inside = mouth("coal lump", 1.5 if not raw else 2.5, "raw clay" if raw else "fired clay", 5.6)
    courses = [(0, 3, 16), (3, 5, 21), (8, 6, 24), (14, 4, 20), (18, 2, 17), (20, 2, 20)]
    for c, (y, hgt, wide) in enumerate(courses):
        last = c == len(courses) - 1
        top = topped(wall(("pot", c)), inside) if last else wall(("pot", c))
        side = topped(wall(("pot", c, "x")), inside) if last else wall(("pot", c, "x"))
        course(m, y, hgt, wide, top, None, None, "square")
        course(m, y, hgt, wide, None, side, f"c{c}", "cross")
    for k, x in enumerate([1.5, 28.5]):
        m.box((x, 10, 14), (2, 3, 4), wall(("lug", k)))
    m.box((14, 20.5, 3.75), (4, 2, 2), wall("lip"))
    if raw:
        return m.write("clay", "a round pot of wet clay, not yet fired", item=0.5)
    files = m.write("clay", "a round clay crucible with lugs and a lip, empty")
    path = OUT / "crucible.toml"
    path.write_text(path.read_text(encoding="utf-8").replace("clutter, ADR 0082", "a block's model, ADR 0141, 0324"), encoding="utf-8")
    return files


def campfire():
    """The cooking fire as a block's model (ADR 0251), well filled (the developer, 2026-12-01): a ring of nine big
    stones of different sizes a block wide, a few smaller ones piled on them out of line, a bed of embers, two logs
    lying across it and five leaning in over it as a rough cone, each at its own lean. Its `working` state: fire
    and smoke from the middle, the furnace's sound, a warm light (the points are in the model's voxels, 4 px each)."""
    import math
    m = Model("campfire", w=256)
    m.box((6, 0, 6), (20, 1, 20), coals("embers"))
    for k in range(9):
        a = 2 * math.pi * (k + 0.3 * rnd("ring a", k)) / 9
        sx, sy, sz = 6 + k % 3, 5 + 2 * (k % 2), 6 + (k + 1) % 3
        r = 12 + 1.5 * rnd("ring r", k)
        x, z = 16 + r * math.cos(a) - sx / 2, 16 + r * math.sin(a) - sz / 2
        m.box((round(x * 4) / 4, 0, round(z * 4) / 4), (sx, sy, sz), stone(("ring", k), moss=0.2 * (k % 3 == 0)), (0, 41 * k + 7, 0))
        if k % 2 == 0:  # a smaller stone piled on it, out of line
            m.box((round(x * 4) / 4 + 0.5, sy - 1, round(z * 4) / 4 + 1), (5, 4, 4), stone(("ring top", k)), (6, 63 * k + 20, 8))
    for k, (yaw, y) in enumerate([(20, 1), (105, 3)]):  # logs lying across the embers
        m.box((8, y, 14.5), (16, 3, 3), rock("twig", ("fire log", k), 0.4), (0, yaw, 0))
    for k in range(5):  # leaning in as a rough cone: each a log upright, tipped (about x) and turned (about y)
        yaw, lean, n = 72 * k + 25 * rnd("lean yaw", k), 28 + 14 * rnd("lean", k), 14 + k % 3
        d = (n / 2) * math.sin(math.radians(lean))
        mx, mz = 16 - d * math.sin(math.radians(yaw)), 16 - d * math.cos(math.radians(yaw))
        m.box((round((mx - 1.5) * 4) / 4, 1.5 + (n / 2) * (math.cos(math.radians(lean)) - 1), round((mz - 1.5) * 4) / 4), (3, n, 3),
              rock("twig", ("fire stick", k), 0.4), (lean, yaw, 0))
    files = m.write("stone", "a ring of piled stones round embers, logs across them and leaning in")
    path = OUT / "campfire.toml"
    path.write_text(path.read_text(encoding="utf-8").replace("clutter, ADR 0082", "a block's model, ADR 0251") + """
# the middle of the sticks, and over them (ADR 0050)
[[point]]
name = "flame"
part = "body"
at = [4, 1, 4]

[[point]]
name = "light"
part = "body"
at = [4, 6, 4]

[[point]]
name = "chimney"
part = "body"
at = [4, 3.5, 4]

# working: the fire burns and smoke rises, it crackles and glows warm
[[state]]
name = "working"
effects = [{ effect = "fire", point = "flame" }, { effect = "smoke", point = "chimney" }]
sound = "fire"
light = { point = "light", colour = "fire lit", strength = 1.5 }
""", encoding="utf-8")
    return files


def cooked(seed):
    """A cooked cut: browned, darker at its edges, the fat gone golden, a char line or two across its top."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.9
        if face == "top" and (x + y) % 6 == 0:
            return R("coal lump", 2 + n)
        if (face == "top" and (y == 0 or x == 0)) or (face != "top" and y <= 1):
            return R("fat", 3 + n)
        return R("leather", (2.4 if (x + 2 * y) % 5 == 0 else 3.2) + n)
    return p


def wood(seed, plank=0):
    """Sawn wood: grain in short streaks along x, lit from above; `plank`: a top face's boards, a dark seam every
    that many pixels, their ends staggered."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x // 4, y) - 0.5) * 1.2 + (rnd(seed, face, x, y) - 0.5) * 0.5
        if face == "bottom":
            return R("bench wood", 1.8)
        if face == "top":
            t = 5.2 + n
            if plank and (y % plank == plank - 1 or (x + 11 * (y // plank)) % 17 == 0):
                t -= 2.0
            return R("bench wood", t)
        return R("bench wood", 4.6 - 2.0 * y / max(1, h - 1) + n * 0.8)
    return p


def workbench():
    """The workbench as a block's model (ADR 0140): a heavy table a block wide, a plank top on four legs with a rail
    between them, a hand axe and a stick left lying on it."""
    m = Model("workbench", w=128)
    m.box((1, 26, 1), (30, 4, 30), wood("top", 6))
    for k, (x, z) in enumerate([(2, 2), (26, 2), (2, 26), (26, 26)]):
        m.box((x, 0, z), (4, 26, 4), wood(("leg", k)))
    for k, z in enumerate([3, 27]):
        m.box((6, 9, z), (20, 3, 2), wood(("rail", k)))
    for k, x in enumerate([3, 27]):
        m.box((x, 9, 6), (2, 3, 20), wood(("rail", 2 + k)))
    m.box((7, 30, 9), (7, 2, 5), axe("bench axe", True), (0, 25, 0))
    m.box((17, 30, 18), (10, 1, 2), rock("twig", "bench stick"), (0, -30, 0))
    files = m.write("log", "a plank table on four legs, a hand axe and a stick on it")
    path = OUT / "workbench.toml"
    path.write_text(path.read_text(encoding="utf-8").replace("clutter, ADR 0082", "a block's model, ADR 0140"), encoding="utf-8")
    return files


def chest():
    """The wooden chest (lane C, the developer's call): a plank box on the floor with a lid a little wider, two
    copper bands round it and a copper hasp at the front (-z)."""
    m = Model("chest", w=128)
    m.box((3, 0, 5), (26, 18, 22), wood("chest body", 6))
    m.box((2, 18, 4), (28, 6, 24), wood("chest lid", 6))
    for k, x in enumerate([7, 23]):
        m.box((x, -0.5, 4.5), (2, 25, 23), metal(("chest band", k)))
    m.box((14, 15, 3.5), (4, 6, 1), metal("chest hasp"))
    files = m.write("log", "a plank chest, a lid, copper bands and a hasp")
    block_model("chest", "", "0261")
    return files


# The BlockCutter (ADR 0420) is drawn by tools/paint_building.py since 2026-12-09 (the look pass).


def block_model(name, note, adr="0213"):
    """A block's model (not clutter): the note says so."""
    path = OUT / f"{name}.toml"
    path.write_text(path.read_text(encoding="utf-8").replace("clutter, ADR 0082", f"a block's model, ADR {adr}"), encoding="utf-8")


def woodwork():
    """The planks' furniture (ADR 0213): a chair, a table, a door and its open twin, each a block's model in the
    workbench's sawn wood. The door's panel lies along the cell's x at its -z edge; open, it has swung about its
    -x edge to lie along z."""
    written = []
    m = Model("chair", w=128)
    m.box((5, 14, 5), (22, 3, 22), wood("seat", 6))
    for k, (x, z) in enumerate([(6, 6), (23, 6), (6, 23), (23, 23)]):
        m.box((x, 0, z), (3, 14, 3), wood(("chair leg", k)))
    m.box((5, 17, 5), (22, 3, 3), wood("back rail low"))
    m.box((5, 28, 5), (22, 3, 3), wood("back rail top"))
    for k, x in enumerate([6, 12, 18, 23]):
        m.box((x, 20, 5.5), (3, 8, 2), wood(("slat", k)))
    written += m.write("log", "a plank chair, a slatted back")
    block_model("chair", "")
    m = Model("table", w=128)
    m.box((0, 27, 0), (32, 3, 32), wood("table top", 8))
    for k, (x, z) in enumerate([(2, 2), (27, 2), (2, 27), (27, 27)]):
        m.box((x, 0, z), (3, 27, 3), wood(("table leg", k)))
    written += m.write("log", "a plank table on four legs")
    block_model("table", "")
    # the door and its open twin are drawn by tools/paint_building.py since 2026-12-09 (the look pass)
    # the bed (ADR 0287): a low plank frame, a woven fibre mattress whose top is the seat's height (phys::SEAT_H,
    # 0.45 m: 14.4 px), and a headboard at -z; till now drawn as a planks cube a metre high
    # two cells long since 2026-12-12, as it lies placed (`bed_halves`): the item's picture read as a square box
    m = Model("bed", w=256)
    for k, (x, z) in enumerate([(1, -15), (28, -15), (1, 44), (28, 44)]):
        m.box((x, 0, z), (3, 6, 3), wood(("bed leg", k)))
    m.box((0, 6, -16), (32, 4, 64), wood("bed frame", 8))
    m.box((1, 10.4, -14), (30, 4, 59), weave("mattress", "reed"))
    m.box((5, 14.4, 35), (22, 4, 9), weave("pillow", "reed"))
    m.box((0, 10, -16), (32, 6, 2), wood("footboard"))
    m.box((0, 10, 45), (32, 14, 3), wood("headboard"))
    written += m.write("log", "a low plank bed, a woven fibre mattress, a headboard")
    block_model("bed", "", "0287")
    # the fibre bedroll (the developer, 2026-12-09): a pallet of bundled fibre laid on the ground, its top the seat's
    # height (14.4 px), a rolled fibre pillow at the head (-z); woven reed and grass, no wood
    # (two cells long and thin since 2026-12-12, as it lies placed: `bedroll_halves`)
    m = Model("fibre bedroll", w=256)
    m.box((2, 0, -16), (28, 4, 62), weave("bedroll mat", "reed"))
    m.box((5, 4, 37), (22, 4, 8), weave("bedroll pillow", "reed"))
    for k, z in enumerate([-10, 6, 26]):  # twine tied round the mat, off its bottom face
        m.box((1.5, 0.02, z), (29, 4, 2), rock("twig", ("bedroll tie", k)))
    written += m.write("log", "a fibre bedroll: a thin woven mat two cells long, a rolled pillow")
    block_model("fibre bedroll", "", "2026-12-09 recipe calls")
    return written + bed_halves() + bedroll_halves()


def bed_halves():
    """The two-cell bed (ADR 0287, the developer: "beds are 2 blocks"): its foot half and its head half, each a
    cell's model, the head at +z in both, so laid end to end along a turn they read as one bed 2 m long: a low plank
    frame on four legs, a woven mattress whose top is the seat's height (14.4 px), a low footboard, a fibre pillow
    and a headboard at the head end."""
    written = []
    m = Model("bed foot", w=128)
    for k, x in enumerate([1, 28]):
        m.box((x, 0, 1), (3, 6, 3), wood(("bed foot leg", k)))
    m.box((0, 6, 0), (32, 4, 32), wood("bed foot frame", 8))
    m.box((1, 10.4, 2), (30, 4, 30), weave("bed foot mattress", "reed"))
    m.box((0, 10, 0), (32, 6, 2), wood("footboard"))
    written += m.write("log", "a bed's foot half: a low plank frame, a woven mattress, a footboard")
    block_model("bed foot", "", "0287")
    m = Model("bed head", w=128)
    for k, x in enumerate([1, 28]):
        m.box((x, 0, 28), (3, 6, 3), wood(("bed head leg", k)))
    m.box((0, 6, 0), (32, 4, 32), wood("bed head frame", 8))
    m.box((1, 10.4, 0), (30, 4, 29), weave("bed head mattress", "reed"))
    m.box((5, 14.4, 19), (22, 4, 9), weave("pillow", "reed"))
    m.box((0, 10, 29), (32, 14, 3), wood("bed headboard"))
    written += m.write("log", "a bed's head half: a low plank frame, a woven mattress, a pillow, a headboard")
    block_model("bed head", "", "0287")
    return written


def bedroll_halves():
    """The fibre bedroll two cells long (the developer, 2026-12-09: "2 block long and less chunky"): a thin woven mat
    on the ground, its top the bedroll's `seat_h` (0.125 m: 4 px), laid end to end as the bed's halves (head at +z),
    two twine ties across the foot and a rolled fibre pillow at the head."""
    written = []
    m = Model("bedroll foot", w=128)
    m.box((2, 0, 0), (28, 4, 32), weave("bedroll foot mat", "reed"))
    for k, z in enumerate([6, 22]):
        m.box((1.5, 0.02, z), (29, 4, 2), rock("twig", ("bedroll foot tie", k)))
    written += m.write("log", "a fibre bedroll's foot half: a thin woven mat, two ties")
    block_model("bedroll foot", "", "2026-12-09 bug reports")
    m = Model("bedroll head", w=128)
    m.box((2, 0, 0), (28, 4, 30), weave("bedroll head mat", "reed"))
    m.box((5, 4, 21), (22, 4, 8), weave("bedroll head pillow", "reed"))
    m.box((1.5, 0.02, 10), (29, 4, 2), rock("twig", ("bedroll head tie", 0)))
    written += m.write("log", "a fibre bedroll's head half: a thin woven mat, a rolled pillow")
    block_model("bedroll head", "", "2026-12-09 bug reports")
    return written


def ladder():
    """The ladder (draft ADR crouch-and-ladders): two stick rails and five rungs lashed across them, against the cell's
    +z edge, which its row's `turn` lays along the wall it faces."""
    m = Model("ladder", w=128)
    for k, x in enumerate([4, 25]):
        m.box((x, 0, 28), (3, 32, 3), rock("twig", ("ladder rail", k)))
    for k, y in enumerate([3, 9.5, 16, 22.5, 29]):
        m.box((5, y, 28.5), (22, 2, 2), rock("twig", ("ladder rung", k)))
    files = m.write("log", "a ladder of sticks against the wall")
    block_model("ladder", "", "crouch-and-ladders (draft)")
    return files


def cord(seed):
    """Plant cord wound round: tan turns slanting across, a dark line between, a loose fibre now and then."""
    def p(face, x, y, w, h):
        band = (x + y) % 3
        return R("cord", (2.0 if band == 0 else 4.2 + 0.6 * (band == 1)) + (rnd(seed, face, x, y) - 0.5) * 0.8)
    return p


def weave(seed, ramp="reed"):
    """Woven reed: over-under squares two pixels a side, alternately lit and shaded, the top a rim of bound ends."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.8
        if face == "bottom":
            return R(ramp, 1.5)
        over = (x // 2 + y // 2) % 2
        return R(ramp, (4.6 if over else 2.6) + (0.6 if face == "top" else 0) - (1 if x % 2 == over else 0) * 0.5 + n)
    return p


def topped(side, top):
    """`side` painting a box's sides and bottom, `top` its top: a pot's or bucket's open mouth."""
    return lambda face, x, y, w, h: top(face, x, y, w, h) if face == "top" else side(face, x, y, w, h)


def mouth(ramp, t, rim_ramp, rim_t):
    """A box's top seen as an open mouth: a rim one pixel wide in `rim_ramp`, the inside flat in `ramp`."""
    def p(face, x, y, w, h):
        if min(x, y, w - 1 - x, h - 1 - y) == 0:
            return R(rim_ramp, rim_t)
        return R(ramp, t + (0.8 if (x + y) % 5 == 0 else 0))
    return p


def meat(seed):
    """A raw cut: deep red with paler streaks of muscle, a band of creamy fat along its top edge and its rim."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.9
        if face == "bottom":
            return R("meat", 1.5)
        if (face == "top" and (y == 0 or x == 0)) or (face != "top" and y <= 1):
            return R("fat", 4.5 + n)
        return R("meat", (4.2 if (x + 2 * y) % 5 == 0 else 3) + n)
    return p


# Carried things that drew as a block's cube in a slot (2026-11-26, the developer: "not quite clear what is what"):
# each its own model, so its picture says what it is.
def carried():
    written = []
    # the three worn packs (basket, hide pack, frame pack) moved to tools/paint_packs.py (2026-12-05): they are
    # finished models now, not drafts, and that script owns their files
    m = Model("raw meat")
    m.box((9, 0, 11), (14, 5, 10), meat("raw meat"))
    m.box((23, 1.5, 14), (4, 2, 3), rock("fat", "meat bone", 1.5))
    written += m.write("clay", "a raw cut, fat along its edge, the bone showing", item=0.4)
    m = Model("cooked meat")
    m.box((9, 0, 11), (14, 4, 10), cooked("cooked meat"))
    m.box((23, 1, 14), (4, 2, 3), rock("fat", "cooked bone", 0.5))
    written += m.write("mud", "a cooked cut, browned and charred across, the bone showing", item=0.4)
    return written + moulds()


# The crucible's moulds (ADR 0323): one a shape, a fired clay slab 16 x 12 px whose top is hollowed to the head it
# casts; '#' the hollow, seen from above (x along the slab, rows along z).
MOULDS = {
    "pick head": ["................", "................", "................", "....########....", "..###......###..", ".##....##....##.",
                  "..#....##....#..", ".......##.......", "................", "................", "................", "................"],
    "axe head": ["................", "................", "..........##....", "...###...####...", "..##.##########.", "..##.##########.",
                 "...###...####...", "..........##....", "................", "................", "................", "................"],
    "shovel head": ["................", "......####......", ".......##.......", "....########....", "...##########...", "...##########...",
                    "...##########...", "....########....", ".....######.....", ".......##.......", "................", "................"],
    "knife blade": ["................", "................", "................", "................", "................", ".##.............",
                    ".###########....", ".############...", ".##.............", "................", "................", "................"],
    "hammer head": ["................", "................", "................", "................", "...##########...", "...##########...",
                    "...####..####...", "...##########...", "...##########...", "................", "................", "................"],
    "saw blade": ["................", "................", "................", "................", "................", ".##############.",
                  ".##############.", ".#.#.#.#.#.#.#..", "................", "................", "................", "................"],
    "hoe head": ["................", "................", "................", "..##............", "..##########....", "..##.....####...",
                 ".........####...", ".........####...", ".........####...", "................", "................", "................"],
}


def hollow(shape, seed, ramp="fired clay"):
    """A mould's top: the slab's lit clay, its edge a pixel paler, the hollow dark (fired: sooted from the metal)."""
    raw = ramp == "raw clay"
    def p(face, x, y, w, h):
        n = (rnd(seed, x, y) - 0.5) * 0.8
        if MOULDS[shape][y][x] == "#":
            return R(ramp, (2.4 if raw else 1.0) + n + (0.6 if (x + y) % 4 == 0 else 0))
        return R(ramp, (6.2 if min(x, y, w - 1 - x, h - 1 - y) == 0 else 5.4) + n)
    return p


def wet(seed):
    """Raw clay's sides: smooth and damp, darker at the foot, a finger's smear here and there."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.6
        smear = rnd(seed, face, x // 3, y // 2) < 0.12
        return R("raw clay", 4.4 - 1.2 * y / max(1, h - 1) + (0.9 if smear else 0) + n)
    return p


def moulds():
    """Each shape twice: raw (ADR 0323: wet clay, made at the grid) and fired at a fire (the mould itself)."""
    written = []
    for shape in MOULDS:
        m = Model(f"raw {shape} mould")
        m.box((8, 0, 10), (16, 4, 12), topped(wet((shape, "raw")), hollow(shape, ("raw", shape), "raw clay")))
        written += m.write("clay", f"a slab of wet clay pressed to a {shape}, not yet fired", item=0.5)
        m = Model(f"{shape} mould")
        m.box((8, 0, 10), (16, 4, 12), topped(clay((shape, "mould")), hollow(shape, shape)))
        written += m.write("clay", f"a fired clay slab hollowed to a {shape}", item=0.5)
    return written


def stones(seed):
    """Fieldstones laid dry as a furnace's footing: rounded grey stones, dark joints between them, earth on the lowest."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.9
        if face in ("top", "bottom"):
            return R("pebble", 3.5 + n)
        row = y // 3
        col = (x + 3 * (row % 2) + int(3 * rnd(seed, face, row))) // 5
        if y % 3 == 2 or (x + 3 * (row % 2) + int(3 * rnd(seed, face, row))) % 5 == 4:
            return R("pebble", 0.8 + n * 0.5)
        return R("pebble", 3.6 + 1.6 * rnd(seed, face, row, col) - 0.4 * (y % 3) + n)
    return p


def throat(seed):
    """The shaft's open top seen from above: a rim of clay, then the charcoal glowing down the throat."""
    def p(face, x, y, w, h):
        if face != "top":
            return clay(seed)(face, x, y, w, h)
        edge = min(x, y, w - 1 - x, h - 1 - y)
        if edge < 2:
            return R("fired clay", 5.2 - edge + (rnd(seed, x, y) - 0.5))
        return coals(seed)(face, x, y, w, h)
    return p


def glow(seed):
    """The tapping arch's mouth: dark at its edge, slag glowing orange inside."""
    def p(face, x, y, w, h):
        edge = min(x, w - 1 - x, h - 1 - y)
        if edge == 0:
            return R("coal lump", 0.5)
        return R("ember", 3.5 + 1.5 * edge + 2 * rnd(seed, face, x, y))
    return p


def ring(m, n, r, size, paint, key):
    """`n` stones of one painting in a ring of radius `r` px round the cell's middle, each turned its own way."""
    import math
    for k in range(n):
        a = 2 * math.pi * (k + 0.5) / n
        x, z = 16 + r * math.cos(a) - size[0] / 2, 16 + r * math.sin(a) - size[2] / 2
        m.box((round(x * 4) / 4, 0, round(z * 4) / 4), size, paint, (0, 37 * k + 11, 0), share=key)


def course(m, y, hgt, wide, top, side, key, part):
    """One course of an eight-sided shaft (`part` "square" or "cross"): the square `wide` px a side, or the box
    `wide` + 2 by `wide` - 6 and the same box turned a quarter (one net), a quarter pixel higher each so no two tops
    share a plane."""
    if part == "square":
        m.box((16 - wide / 2, y, 16 - wide / 2), (wide, hgt, wide), top)
    else:
        sx, sz = wide + 2, wide - 6
        for k in range(2):
            m.box((16 - sx / 2, y + 0.25 * (k + 1), 16 - sz / 2), (sx, hgt, sz), side, (0, 90 * k, 0), share=key)


def bloomery():
    """The bloomery as a block's model (ADR 0284): a clay shaft furnace (its stones gone, the developer, 2026-12-01), narrowing in
    three courses to an open throat where the charcoal glows; a tapping arch low on the front (-z) glowing with slag,
    a clay blowpipe (the tuyere) into its side. Eight-sided from three crossed boxes a course, as the crucible.
    Its `working` state: fire in the throat and smoke over it, the furnace's sound, a warm light. 1.5 blocks tall
    (the developer, 2026-12-01): its top half block stands in the cell over it, which stays free (shortcut)."""
    m = Model("bloomery", w=256)
    for c, (y, hgt, wide) in enumerate([(0, 17, 24), (17, 16, 20), (33, 15, 16)]):
        course(m, y, hgt, wide, throat("throat") if c == 2 else clay(("course", c)), None, None, "square")
        course(m, y, hgt, wide, None, throat(("throat", "x")) if c == 2 else clay(("course", c, "x")), f"c{c}", "cross")
    m.box((11, 1, 2.5), (10, 9, 1), glow("arch"))
    m.box((28.5, 7, 14), (3, 3, 4), clay("tuyere"))
    files = m.write("clay", "a clay shaft furnace, its throat and arch glowing")
    path = OUT / "bloomery.toml"
    path.write_text(path.read_text(encoding="utf-8").replace("clutter, ADR 0082", "a block's model, ADR 0284") + """
# the throat's charcoal, and over it (ADR 0050)
[[point]]
name = "flame"
part = "body"
at = [4, 12, 4]

[[point]]
name = "chimney"
part = "body"
at = [4, 13, 4]

# working: a fire in the throat and smoke over it, it roars and glows warm
[[state]]
name = "working"
effects = [{ effect = "fire", point = "flame" }, { effect = "smoke", point = "chimney" }]
sound = "furnace.burn"
light = { point = "flame", colour = "lamp", strength = 1.0 }
""", encoding="utf-8")
    return files


# The hafted flint tools (ADR 0213), reshaped 2026-11-26 (the developer: the copper shapes in stone looked wrong):
# smaller knapped heads, chipped, lashed to the stick with cord wound over the joint: (x, y, z, sx, sy, sz) and
# the handle's height; the lashing covers the stick from a row under the head to a row over it.
FLINT = {
    "pick": ([(12, 21.5, 14.25, 8, 4, 2), (7, 21.5, 15, 5, 3, 2), (20, 21.5, 15, 5, 3, 2), (5, 22, 15.5, 2, 2, 1),
              (25, 22, 15.5, 2, 2, 1)], 25),
    "axe": ([(13, 21, 14.25, 3, 3, 2), (17, 18, 15, 4, 9, 2), (21, 19, 15, 2, 7, 2), (23, 20, 15.5, 1, 5, 1)], 25),
    "shovel": ([(11, 17, 15.5, 10, 7, 1), (12, 24, 15.5, 8, 2, 1), (14, 26, 15.5, 4, 1, 1)], 18),
    "knife": ([(14, 9, 15.5, 4, 7, 1), (14.5, 16, 15.5, 3, 3, 1), (15, 19, 15.5, 2, 1, 1)], 10),
    "hoe": ([(17, 22, 14.25, 5, 3, 2), (21, 16, 15, 6, 8, 2), (22, 14, 15.5, 4, 2, 1)], 25),
}


def round_(m, y, wide, high, key, paint):
    """An eight-sided drum standing on `y`, `wide` across: four boxes crossing."""
    deep = round(wide * 0.414)
    for k in range(4):
        m.box((16 - wide / 2, y + 0.03 * k, 16 - deep / 2), (wide, high, deep), paint((key, k)), (0, 45 * k, 0))


def parts():
    """The parts machines and steam gear share (ADR 0402): a cog, a blown bulb and a gauge (the copper pipe and the pressure tank are
    blocks now, `paint_machines.copper_pipe` and `pressure_tank`, ADR 0418)."""
    copper, bronze, steel = (lambda seed, ramp=r: metal(seed, None, ramp) for r in ("copper nugget", "bronze", "steel"))
    written = []
    m = Model("bronze cog")
    for k in range(4):
        m.box((5, 0.5 + 0.05 * k, 14), (22, 3, 4), bronze(("teeth", k)), (0, 45 * k, 0))
    round_(m, 0.25, 16, 4, "wheel", bronze)
    m.box((13, 0, 13), (6, 6, 6), metal("hub", None, "wrought iron"))
    written += m.write("copper", "a toothed wheel lying flat, an iron hub in it", item=0.4)

    def glass(face, x, y, w, h):
        t = 6.2 if face == "top" or (x in (1, 2) and y < h - 2) else 4.0 + 1.4 * rnd("bulb", face, x, y)
        return R("glint" if t > 6 else "tin", t)
    m = Model("blown glass")
    m.box((12, 6, 12), (8, 10, 8), glass)
    m.box((11, 8, 13), (10, 6, 6), glass)
    m.box((13, 8.1, 11), (6, 6, 10), glass)
    m.box((14, 0, 14), (4, 6, 4), glass)
    written += m.write("snow", "a bulb on its neck", item=0.35)

    def dial(face, x, y, w, h):
        dx, dy = x - (w - 1) / 2, (h - 1) / 2 - y
        if abs(dx - dy) < 0.8 and -1 <= dx <= 4:  # the needle
            return R("ember", 4)
        r = math.hypot(dx, dy)
        return R("wrought iron", 1) if r > 4.4 and (x + y) % 2 and dy > -3 else R("fat", 6.5)
    m = Model("pressure gauge")
    m.box((14, 0, 13.75), (4, 8, 4), copper("stem"))
    m.box((12, 2, 13), (8, 2, 6), bronze("nut"))
    m.box((9, 7, 13), (14, 14, 5), bronze("case"))
    m.box((8, 9, 13.25), (16, 10, 4), bronze("case wide"))
    m.box((11, 5.75, 13.4), (10, 16, 4), bronze("case tall"))
    m.box((10, 8, 17.5), (12, 12, 1), bronze("rim"), sides={"+z": dial})
    written += m.write("copper", "a round dial, its needle up, on a threaded stem", item=0.4)
    # steam on your back: one drum upright on leather straps, and the jetpack's two over their nozzles
    def drum(m, x, n, y=5):
        m.box((x - 4, y, 13), (8, 18, 8), steel((n, "drum")))
        m.box((x - 3, y - 1, 12.25), (6, 20, 9), steel((n, "deep")))
        m.box((x - 5, y + 1, 14), (10, 16, 6), steel((n, "wide")))
        for k, dy in enumerate([3, 13]):
            m.box((x - 5.25, y + dy, 11.75), (11, 2, 10), bronze((n, "band", k)))

    def strap(face, x, y, w, h):
        return R("leather", 3 + rnd("strap", face, x, y))
    m = Model("steam tank", 128)
    drum(m, 16, 0)
    for k, x in enumerate([11.5, 18.5]):
        m.box((x, 6, 9.5), (2, 17, 3), strap)
    m.box((15, 23, 15.5), (2, 4, 2), copper("outlet"))
    m.box((13, 25.5, 14), (6, 6, 2), bronze("gauge"), sides={"+z": dial})
    written += m.write("hematite", "a steel drum on leather straps, its gauge on top", item=0.7)
    m = Model("steam jetpack", 128)
    for n, x in enumerate([9.5, 22.5]):
        drum(m, x, n, 8)
        m.box((x - 2, 4.5, 15), (4, 4, 4), copper((n, "neck")))
        m.box((x - 3, 1.5, 14), (6, 4, 6), bronze((n, "nozzle")))
        m.box((x - 4, 0, 13.25), (8, 2, 8), bronze((n, "mouth")))
        m.box((x - 1, 26, 16), (2, 3, 2), copper((n, "outlet")))
    m.box((9.5, 28, 16.25), (13, 2, 2), copper("crossover"))
    m.box((13, 15.5, 18), (6, 7, 4), bronze("gauge"), sides={"+z": dial})
    for k, x in enumerate([10.75, 19.25]):
        m.box((x, 9, 9.5), (2, 16, 4), strap)
    written += m.write("hematite", "two steel drums side by side over bronze nozzles, a gauge between them", item=0.8)

    # the steam drill: its bit to +x, as a pick's head (a tool in hand is turned so that it points ahead)
    iron = lambda seed: metal(seed, None, "wrought iron")
    m = Model("steam drill", 128)
    m.box((10, 0, 14.5), (3, 10, 3), haft("drill grip"))
    m.box((4, 9, 12), (14, 8, 8), bronze("cylinder"))
    m.box((5, 8, 13), (12, 10, 6), bronze("cylinder tall"))
    m.box((3, 10, 13), (1, 6, 6), iron("cap"))
    for k, x in enumerate([6, 14]):
        m.box((x, 7.5, 11.5), (2, 11, 9), steel(("band", k)))
    m.box((18, 10, 13), (3, 6, 6), iron("chuck"))
    for k, (x, n) in enumerate([(21, 5), (24, 4), (27, 3), (30, 2)]):
        m.box((x, 13 - n / 2, 16 - n / 2), (3, n, n), steel(("bit", k)), (45 * (k % 2), 0, 0))
    m.box((6.5, 18, 15.25), (2, 3, 2), copper("inlet"))
    m.box((1, 20.25, 14.75), (8, 2, 3), copper("hose"))
    written += m.write("hematite", "a bronze cylinder on a grip, a stepped steel bit, its steam pipe over it", item=0.75)

    # the grapple gun, its muzzle to +x as the drill's bit: with its hook in, and out; the hook and a metre of rope along +z
    wire = lambda face, x, y, w, h: R("copper nugget", 4.4 + 1.2 * ((x + y) % 3 == 0) - 2 * ((x + y) % 3 == 1))
    for name in ["grapple gun", "grapple gun fired"]:
        m = Model(name, 128)
        m.box((8, 0, 14.5), (3, 10, 3), haft("gun grip"), (0, 0, -12))
        m.box((4, 9, 13), (12, 6, 6), bronze("breech"))
        m.box((16, 10, 14), (10, 4, 4), steel("barrel"))
        m.box((24.3, 9.5, 13.5), (2, 5, 5), bronze("muzzle"))
        m.box((15, 9.5, 13.5), (2, 5, 5), bronze("collar"))
        # the reel under the barrel, wire wound between two cheeks
        m.box((15, 3.5, 13.5), (5, 5, 5), wire)
        m.box((14.5, 3, 12.5), (6, 6, 1), steel("cheek"))
        m.box((14.5, 3, 18.5), (6, 6, 1), steel("cheek 2"))
        m.box((5, 15, 14.75), (2, 3, 2), copper("inlet"))
        m.box((1.2, 17, 14.5), (6, 2, 3), copper("hose"))
        if name == "grapple gun":
            m.box((26, 11, 15), (5, 2, 2), iron("shank"))
            for k, (dy, dz) in enumerate([(3, 0), (-3, 0), (0, 3), (0, -3)]):
                m.box((27, 11 + dy, 15 + dz), (3, 2, 2), steel(("claw", k)))
            m.box((28.8, 8.5, 15.5), (1, 7, 1), steel("claws"))
            m.box((29.1, 11.5, 12.5), (1, 1, 7), steel("claws 2"))
        written += m.write("hematite", "a steam gun with a reel of wire under its barrel", item=0.7)
    m = Model("grapple hook")
    m.box((15, 15, 0), (2, 2, 10), iron("shank"))
    m.box((10, 15.5, 7), (12, 1, 2), steel("claws"))
    m.box((15.5, 10, 7.1), (1, 12, 2), steel("claws 2"))
    for k, (dx, dy) in enumerate([(5.7, 0.2), (-5.7, 0.2), (0.2, 5.7), (0.2, -5.7)]):
        m.box((15.5 + dx, 15.5 + dy, 3.5), (1, 1, 4), steel(("claw", k)))
    written += m.write("hematite", "four claws round a shank")
    m = Model("grapple rope", 128)
    m.box((15.5, 15.5, 0), (1, 1, 32), wire)
    return written + m.write("copper", "a metre of wire")


def flint_tools():
    written = []
    for kind, (boxes, handle) in FLINT.items():
        cell = COPPER[kind][2]
        m = Model(f"flint {kind}")
        m.box((15, 0, 15), (2, handle, 2), haft((kind, "flint shaft"), wrap="cord"))
        low, top = min(b[1] for b in boxes), max(b[1] + b[4] for b in boxes)
        for k, (x, y, z, sx, sy, sz) in enumerate(boxes):
            m.box((x, y, z), (sx, sy, sz), axe((kind, k), int(top - y - sy)))
        lash = (low - 2, min(top, low + 4)) if kind in ("shovel", "knife") else (low - 1, top + 1)
        m.box((14.5, lash[0], 14.5), (3, int(lash[1] - lash[0]), 3), cord((kind, "binding")))
        written += m.write("slate", "knapped flint bound on a stick with fibre", item=cell)
    return written


def saw():
    """The copper saw (ADR 0213): a long thin cast blade, its teeth along the bottom edge, on a stick handle; the
    blade alone is its cast."""
    written = []
    for name, shaft in [("copper saw", True), ("copper saw blade", False)]:
        m = Model(name)
        y0 = 12 if shaft else 0
        m.box((15, y0, 15.5), (3, 18, 1), metal((name, "blade"), "x-"))
        for k in range(6):
            m.box((14, y0 + 1 + 3 * k, 15.5), (1, 2, 1), metal((name, "tooth", k), "x-"))
        if shaft:
            m.box((15, 0, 15), (2, 12, 2), rock("twig", "saw handle"))
        written += m.write("copper", "a cast copper blade" + (" on a stick" if shaft else ", alone"), item=0.9 if shaft else 0.5)
    return written


def sprig(ramp, seed, fill=0.8, bloom=None, holes=0.0):
    """A plane of a crop's leaves: a mound of soft clumps from a stem, lit at the top, darker at the root; `fill` how
    much of its box it fills (a young plant is thin), `holes` a feathery leaf's gaps (a carrot's), `bloom` a flower
    ramp dotted over its top."""
    def p(face, x, y, w, h):
        dx, dy = (x + 0.5 - w / 2) / (w / 2), (h - y - 0.5) / h
        edge = rnd(seed, x // 2, y // 2, "e") * 0.25
        if dx * dx * (0.6 + dy) + (dy - 0.3) ** 2 > fill * 0.7 - edge:
            # the stem stands up the middle under the leaves
            return R(ramp, 1.5 + 2 * dy) if abs(dx) < 1.5 / w and dy < 0.5 else None
        if holes and rnd(seed, x, y, "h") < holes:
            return None
        if bloom and dy > 0.6 and rnd(seed, x // 2, y // 2, "f") < 0.18:
            return R(bloom, 5 + (x + y) % 2)
        return R(ramp, 1.8 + 3.2 * dy - 0.8 * dx + rnd(seed, x // 3, y // 3) * 1.6 + (rnd(seed, x, y) - 0.5))
    return p


def umbel(seed):
    """A wild carrot's flower head seen from the side: a flat white plate, lit on top."""
    def p(face, x, y, w, h):
        return R("white petal", (6 if face == "top" else 4) + (rnd(seed, face, x, y) - 0.5) * 1.5)
    return p


def crossed(m, w, h, paint, turns=(0, 90), y0=0):
    """Planes `w` x `h` px crossed about the cell's middle (a crop, a wild plant)."""
    for k, t in enumerate(turns):
        m.box((16 - w / 2, y0, 16), (w, h, 0), paint(k), (0, t, 0))


def saplings():
    """A sapling for every tree (data/blocks.toml's `... sapling` rows; the developer, 2026-12-09): a thin stem with two
    or three crossed sprigs of its leaves, the green of its leaves' block. Blocks' models, so `block_model`'s note."""
    written = []
    for ramp in SAPLINGS:
        m = Model(ramp)
        m.box((15.5, 0, 15.5), (1, 9, 1), rock("bench wood", (ramp, "stem"), 0.8))
        crossed(m, 14, 16, lambda k: sprig(ramp, (ramp, k), 0.8), turns=(0, 60, 120), y0=3)
        written += m.write("grass", f"a {ramp}: a thin stem, crossed sprigs of its leaves")
    return written


def farming():
    """Simple farming (ADR ????): the potato and the carrot, the four stages of each
    crop on farmland and the dead crop. Crop stages are blocks' models, so `block_model`'s note."""
    written = []
    m = Model("potato")
    m.box((10, 0, 12), (10, 6, 8), rock("potato skin", "potato", 0.6))
    m.box((11, 6, 13), (8, 1, 6), rock("potato skin", "potato top", 1.0))
    m.box((19, 0.5, 14), (4, 4, 4), rock("potato skin", "potato end", 0.4))
    written += m.write("dirt", "a brown tuber, two lumps", item=0.4)
    m = Model("carrot")
    for k, (x, y, s) in enumerate([(6, 0, 5), (11, 0.5, 4), (15, 1, 3), (18, 1.5, 2), (20, 2, 1)]):
        m.box((x, y, 16 - s / 2), (s if k == 0 else 4, s, s), rock("carrot root", ("carrot", k), 1.2))
    # its leaves stand up from the thick end
    for k, t in enumerate((0, 90)):
        m.box((4, 1, 16), (6, 8, 0), sprig("carrot leaf", ("carrot top", k), 0.9, holes=0.25), (0, t, 0))
    written += m.write("dirt", "an orange root, its leaves at the top", item=0.4)
    # the crops on farmland: (width, height, fill) a stage, the last ripe
    for crop, leaf, holes, bloom in [("potato", "potato leaf", 0.0, "potato flower"), ("carrot", "carrot leaf", 0.3, None)]:
        for s, (w, h, fill) in enumerate([(8, 5, 0.6), (14, 10, 0.75), (20, 15, 0.85), (24, 18, 0.95)], 1):
            m = Model([f"{crop} sprout", f"young {crop}", f"grown {crop}", f"ripe {crop}"][s - 1])
            ripe = s == 4
            crossed(m, w, h, lambda k: sprig(leaf, (crop, s, k), fill, bloom if ripe else None, holes), turns=(0, 60, 120) if s > 2 else (0, 90))
            if ripe and crop == "potato":
                for k, (x, z) in enumerate([(9, 10), (19, 18)]):
                    m.box((x, 0, z), (4, 3, 4), rock("potato skin", ("crop tuber", k), 0.6))
            if ripe and crop == "carrot":
                for k, (x, z) in enumerate([(12, 12.5), (17, 17)]):
                    m.box((x, 0, z), (3, 2, 3), rock("carrot root", ("crop root", k), 1.4))
            written += m.write("grass", f"a {crop} plant, stage {s} of 4" + (", ripe" if ripe else ""))
    m = Model("dead crop")
    crossed(m, 18, 8, lambda k: sprig("dead leaf", ("dead", k), 0.7, holes=0.2))
    written += m.write("dirt", "a withered plant")
    return written


def fish_flank(seed, cooked_):
    """A fish lying on its side (bug list 2026-11-30: the fish items drew a block's colours): its flank on top, dark
    along the back (z 0) and pale to the belly, an eye near the head (x 0); cooked, browned with grill lines."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.8
        back = 1 - (y / max(1, h - 1) if face == "top" else 0.5)
        if face == "top" and x == 2 and y == h // 3:
            return R("eye", 0.5)
        if cooked_:
            if face == "top" and (x + y) % 5 == 0:
                return R("coal lump", 2 + n)
            return R("leather", 2.6 + 1.4 * (1 - back) + n)
        if face == "top" and (x + y) % 3 == 0:
            n += 0.7  # scales catching the light
        return R("flint", 1.5 + 3.0 * (1 - back) + n) if back > 0.45 else R("fish belly", 3.5 + 2.5 * (1 - back) + n)
    return p


def fin(seed, cooked_):
    def p(face, x, y, w, h):
        if face == "top" and (x + 2 > w and y % 2) or rnd(seed, x, y) < 0.08:
            return None  # a ragged fin's edge
        n = (rnd(seed, face, x, y) - 0.5) * 0.8
        return R("coal lump", 2.5 + n) if cooked_ else R("fish fin", 3 + 2 * (y % 2) + n)
    return p


def fish_items():
    """What a killed fish leaves (data/items.toml `raw fish`, `cooked fish`): a fish about 0.6 m long lying on its side,
    its tail fin a plane; cooked, browned and a little shrunk."""
    written = []
    for name, cooked_, colours, note in [("raw fish", False, "clay", "a fish lying on its side, silver flank, tail fin"),
                                         ("cooked fish", True, "mud", "a grilled fish on its side, browned, tail charred")]:
        m = Model(name)
        k = 1 if cooked_ else 0
        m.box((5, 0, 12 + k), (15 - k, 4 - k, 8 - k), fish_flank((name, "body"), cooked_))
        m.box((3, 0.5, 13 + k), (2, 3 - k, 6 - k), fish_flank((name, "head"), cooked_))
        m.box((20 - k, 0.5, 14), (4, 3 - k, 4 - k), fish_flank((name, "tail"), cooked_))
        m.box((24 - k, 1.5, 12), (6, 0, 8), fin((name, "tail fin"), cooked_))
        m.box((9, 2, 8 + k), (8, 0, 4), fin((name, "back fin"), cooked_))
        written += m.write(colours, note, item=0.4)
    return written


def glowing(ramp, seed):
    """A lit part (ADR draft-dev-tools): its ramp's brightest tones, a white-hot middle on each side face."""
    def p(face, x, y, w, h):
        hot = face == "top" or (w > 2 and 0 < x < w - 1)
        return "lamp light" if hot and rnd(seed, face, x, y) > 0.35 else R(ramp, 6.2 + rnd(seed, face, x, y))
    return p


def dev_tools():
    """The dev laser and dev heat gun (ADR draft-dev-tools), standing as the hand holds a tool, the business end up: the
    laser a slim grey emitter on a grip, copper rings, its tip glowing red; the heat gun a chunky body on a grip, its
    wide nozzle glowing orange at the mouth."""
    written = []
    m = Model("dev laser")
    m.box((15, 0, 15), (2, 10, 2), haft("laser grip", grip=0.9))
    m.box((14.5, 10, 14.5), (3, 2, 3), metal("laser ring", None))
    m.box((15, 12, 15), (2, 12, 2), metal("laser body", "x-", "wrought iron"))
    m.box((14.5, 20, 14.5), (3, 1, 3), metal("laser ring 2", None))
    m.box((14.5, 24, 14.5), (3, 2, 3), metal("laser head", "y+", "wrought iron"))
    m.box((15, 26, 15), (2, 3, 2), glowing("berry", "laser tip"))
    written += m.write("stone", "a slim emitter, its tip glowing", item=0.7)
    m = Model("dev heat gun")
    m.box((14.5, 0, 14.5), (3, 9, 3), haft("gun grip", grip=0.95))
    m.box((12, 9, 12), (8, 8, 8), metal("gun body", None, "wrought iron"))
    m.box((13, 17, 13), (6, 3, 6), metal("gun neck", None))
    m.box((11, 20, 11), (10, 3, 10), metal("gun nozzle", "y+"))
    m.box((12, 23, 12), (8, 1, 8), glowing("ember", "gun mouth"))
    written += m.write("copper", "a chunky body and a wide nozzle, its mouth glowing", item=0.8)
    return written


def heap(name, ramp, look, note, lift=0.0, glint=None):
    """A small mound of crushed or powdered stuff, crumbs round its foot."""
    m = Model(name)
    paint = lambda key: (glinted(lump(ramp, lift), 0.06) if glint else lump(ramp, lift))((name, key))
    for k, (x, y, z, w, h, d, t) in enumerate([(8, 0, 9, 16, 2, 14, 0), (10, 2, 10, 12, 2, 11, 25), (12, 4, 12, 8, 2, 8, 50), (14, 6, 14, 4, 1, 4, 10)]):
        m.box((x, y, z), (w, h, d), paint(k), (0, t, 0))
    for k, (x, z) in enumerate([(5, 12), (25, 17), (12, 25), (19, 6)]):
        m.box((x, 0, z), (2, 1, 2), paint(("crumb", k)), (0, 30 * k, 0))
    return m.write(look, note, item=0.5)


def tank(name, ramp, look, note):
    """A pressure bottle standing on its foot: a drum in two bands of its contents' colour, a valve on its neck."""
    m = Model(name)
    steel = lambda key: metal((name, key), None, "steel")
    round_(m, 0.5, 12, 20, "drum", steel)
    round_(m, 20.5, 8, 2, "shoulder", steel)
    for k, y in enumerate([4, 15]):
        round_(m, y, 14, 3, ("band", k), lambda key: metal((name, key), None, ramp))
    m.box((14.4, 22, 14.4), (3, 3, 3), metal("neck", None, "bronze"))
    m.box((12, 25, 15), (8, 1, 2), metal("valve", None, "copper nugget"))
    return m.write(look, note, item=0.5)


def chemistry():
    """The items of Luna's and the electric age's chemistry, the telescope and the space suit, drawn as cubes of another block till
    ADR 0452."""
    written = []
    for name, ramp, look, lift in [("crushed chalcopyrite", "gold nugget", "chalcopyrite", -1), ("crushed malachite", "malachite", "malachite", 0), ("crushed cassiterite", "tin pebble", "cassiterite", 0),
                                   ("crushed hematite", "iron pebble", "hematite", 0), ("crushed galena", "lead pebble", "galena", 0)]:
        written += heap(name, ramp, look, "a mound of crushed ore", lift, glint=True)
    written += heap("rare earth oxide", "fired clay", "fresh regolith", "a mound of pale powder", 0.5)
    written += heap("thorium oxide", "white petal", "kreep", "a mound of near white powder", 0.5)
    written += heap("reduced ilmenite", "coal lump", "ilmenite", "dark metal sponge with bright iron in it", 1.5, glint=True)
    for name, ramp, look, note in [("empty tank", "pebble", "iron-nickel", "a steel bottle, its bands bare"), ("water tank", "water", "ice", "a steel bottle in blue bands"),
                                   ("hydrogen tank", "red petal", "coral", "a steel bottle in red bands"), ("oxygen tank", "meadow green", "grass", "a steel bottle in green bands")]:
        written += tank(name, ramp, look, note)
    # latex: a wooden bowl of it; rubber: a cured sheet rolled up
    m = Model("latex")
    for k in range(4):
        m.box((8 + 0.02 * k, 0.03 * k, 13), (16, 5, 6), wood(("bowl", k)), (0, 45 * k, 0))
        m.box((9.5, 4.2 + 0.03 * k, 13.5), (13, 1, 5), lump("white petal", 1.5)(("milk", k)), (0, 45 * k, 0))
    written += m.write("snow", "a wooden bowl of white milk", item=0.45)
    m = Model("rubber")
    dull = lambda face, x, y, w, h: R("coal lump", 2.2 + 0.8 * rnd("rubber", face, x, y) + (0.8 if face == "top" else 0))
    roll = lambda face, x, y, w, h: R("coal lump", 4 if int(math.hypot(x - 3.5, y - 3.5)) % 2 else 1.5)
    m.box((6, 0, 12), (20, 8, 8), dull, sides={"+x": roll, "-x": roll})
    m.box((6.5, 0.1, 19.5), (19, 1, 7), dull)
    for k, x in enumerate([9, 21]):
        m.box((x, -0.2, 11.8), (2, 9, 9), cord(("rubber", k)))
    written += m.write("coal", "a sheet of black rubber, rolled and tied", item=0.45)
    # the magnet: a horseshoe in red, its poles bare
    m = Model("rare earth magnet")
    red = lambda key: metal(("magnet", key), None, "red petal")
    m.box((8, 0, 8), (16, 5, 6), red("back"))
    for k, x in enumerate([8, 19]):
        m.box((x + 0.1 - 0.2 * k, 0.05, 13.5), (5, 5, 8), red(k))
        m.box((x + 0.2 - 0.4 * k, 0.1, 21), (5, 5, 5), metal(("pole", k), None, "tin"))
    written += m.write("iron", "a red horseshoe, its poles bare metal", item=0.45)
    # helium-3: a sealed glass flask, something glowing pale in it
    m = Model("helium-3")
    gas = lambda face, x, y, w, h: R("glint" if 1 < x < w - 2 and 2 < y < h - 2 and (x + y) % 3 else "water", 6.5)
    m.box((12, 2, 12), (8, 14, 8), gas)
    for k, y in enumerate([0, 15.5]):
        m.box((11, y, 11), (10, 3, 10), metal(("cap", k), None, "bronze"))
    m.box((14.5, 18.5, 14.5), (3, 3, 3), metal("tap", None, "steel"))
    written += m.write("ice", "a glass flask of gas between two bronze caps", item=0.45)
    # silicon: a boule, cut flat at one end
    m = Model("silicon")
    boule = crystal("flint", 0.5)
    for k in range(4):
        m.box((5 + 0.03 * k, 7 - 4, 16 - 1.65), (19, 8, 3), boule(("boule", k)), (45 * k, 0, 0))
    m.box((24, 5.5, 14.5), (4, 3, 3), boule("seed"))
    written += m.write("stone", "a grey crystal bar, drawn out to its seed", item=0.5)
    # rocket propellant: the two bottles strapped together
    m = Model("rocket propellant", 128)
    for n, (x, ramp) in enumerate([(9, "red petal"), (23, "meadow green")]):
        m.box((x - 5, 0, 11), (10, 22, 10), metal((n, "bottle"), None, "steel"))
        m.box((x - 4, 22, 12), (8, 2, 8), metal((n, "top"), None, "steel"))
        m.box((x - 5.5, 14, 10.5), (11, 4, 11), metal((n, "mark"), None, ramp))
        m.box((x - 1, 24, 15), (2, 3, 2), metal((n, "outlet"), None, "copper nugget"))
    m.box((9, 26, 15.2), (14, 2, 2), metal("joint", None, "copper nugget"))
    m.box((13.5, 6, 10.2), (5, 3, 12), metal("clamp", None, "wrought iron"))
    written += m.write("hematite", "a hydrogen and an oxygen bottle on one valve", item=0.6)
    # the telescope: three draws of brass, leather round the first
    m = Model("telescope")
    glassy = lambda face, x, y, w, h: R("water", 6.5 if x + y < w else 4) if 0 < x < w - 1 and 0 < y < h - 1 else R("bronze", 5)
    m.box((3, 4, 12), (13, 8, 8), lambda face, x, y, w, h: R("leather", 3.5 + rnd("tube", face, x, y)))
    m.box((1, 3, 11), (3, 10, 10), metal("bell", None, "bronze"), sides={"-x": glassy})
    m.box((15, 3.5, 11.5), (2, 9, 9), metal("ring", None, "bronze"))
    m.box((17, 5, 13), (7, 6, 6), metal("draw", None, "bronze"))
    m.box((24, 6, 14), (5, 4, 4), metal("last draw", None, "copper nugget"))
    m.box((28.5, 5.5, 13.5), (2, 5, 5), metal("eyepiece", None, "wrought iron"))
    written += m.write("copper", "a brass telescope drawn out, leather round its tube", item=0.6)
    # the space suit, folded on its back: the body, arms at its sides, the helmet with its gold visor on top
    m = Model("space suit", 128)
    cloth = lambda key: lump("fat", 1.2)(("suit", key))
    visor = lambda face, x, y, w, h: R("gold nugget", 7 if x + y < 4 else 4.5) if 0 < x < w - 1 and 0 < y < h - 1 else R("steel", 3)
    m.box((10, 7, 12), (12, 12, 7), cloth("body"))
    for k, x in enumerate([5.5, 21.5]):
        m.box((x, 7.5, 13), (5, 11, 5), cloth(("arm", k)))
        m.box((x - 0.25, 6, 12.75), (5, 2, 5), metal(("cuff", k), None, "steel"))
    for k, x in enumerate([10.25, 16.25]):
        m.box((x, 0, 12.5), (5, 8, 6), cloth(("leg", k)))
    m.box((11, 19, 11), (10, 9, 9), cloth("helmet"), sides={"+z": visor})
    m.box((12, 8, 8.5), (8, 12, 4), metal("pack", None, "steel"))
    m.box((13, 11, 18.5), (6, 4, 1), metal("panel", None, "ember"))
    written += m.write("snow", "a white suit, its gold visor up", item=0.8)
    return written


def make():
    written = cast() + cast("bronze", "bronze") + ingot("tin", "tin", "cassiterite") + ingot("lead", "lead pebble", "cassiterite") + circuitry() + forged("iron", "wrought iron") + forged("steel", "steel") + parts() + wire() + plate("copper", "copper nugget", "copper") + plate("bronze", "bronze", "copper") + plate("iron", "wrought iron", "hematite") + plate("steel", "steel", "hematite") + steel_steps() + fire_kit() + crucible() + crucible(raw=True) + bloomery() + campfire() + workbench() + chest()
    written += woodwork() + ladder() + flint_tools() + saw() + carried() + farming() + saplings() + fish_items() + dev_tools() + chemistry() + electric_kit()
    m = Model("fallen leaves")
    for k, (x, z) in enumerate([(6, 8), (16, 14), (11, 20), (20, 6)]):
        m.box((x, 0.5, z), (6, 0, 5), leaf("fallen leaves", k), (0, 40 * k, 0))
    written += m.write("autumn orange", "flat leaves on the ground")
    # sizes that read from standing height (bug 2026-11-13_14-24-52, ADR 0099): a fallen branch 0.6-0.9 m with a
    # side twig, stones 0.2-0.35 m
    m = Model("twigs")
    for k, (x, z, n, w, t) in enumerate([(3, 12, 28, 4, 20), (9, 20, 20, 3, -35), (14, 6, 12, 2, 70)]):
        m.box((x, 0, z), (n, w, w), rock("twig", ("twig", k)), (0, t, 0))
    written += m.write("log", "a fallen branch and sticks crossing")
    for alt, stones in enumerate([[(6, 8, 10, 5, 8), (19, 16, 7, 4, 7), (12, 22, 5, 3, 4)], [(8, 10, 11, 6, 9), (21, 7, 6, 3, 5)]]):
        m = Model("pebbles" + (f".{alt}" if alt else ""))
        for k, (x, z, sx, sy, sz) in enumerate(stones):
            # a base and a smaller cap on it: a rounded stone, not a brick
            low = max(2, sy - 2)
            m.box((x, 0, z), (sx, low, sz), stone(("pebble", alt, k)), (0, 25 * k, 0))
            if sx > 4:
                m.box((x + 1, low, z + 1), (sx - 2, sy - low, sz - 2), stone(("pebble", alt, k, "cap")), (0, 25 * k, 0))
        written += m.write("stone", "a few stones")
    m = Model("stick")
    # a thin crooked branch, a fork and a broken stub on it (bugs/2026-12-16_18-30-05: one thick bar was no stick)
    for k, (at, size, turn) in enumerate([((2, 0.5, 14), (24, 2, 2), 8), ((25.3, 0.75, 13.8), (6, 1, 1), -20),
                                          ((16, 1, 16.8), (8, 1, 1), -42), ((8, 1, 13.5), (4, 1, 1), 55)]):
        m.box(at, size, rock("twig", ("stick", k)), (0, turn, 0))
    written += m.write("log", "one crooked stick with a fork")
    m = Model("loose stone")
    for k, (x, y, z, sx, sy, sz) in enumerate([(10, 0, 10, 12, 4, 10), (11, 4, 11, 10, 2, 8), (13, 6, 12, 6, 1, 5)]):
        m.box((x, y, z), (sx, sy, sz), stone(("stone", k), moss=0.5 if k == 2 else 0.25), (0, 20, 0))
    written += m.write("stone", "a stone of two fists, tilted")
    m = Model("mushroom")
    # (twice its first size: bugs/2026-12-12_09-19-14)
    m.box((14, 0, 14), (4, 7, 4), rock("mushroom stem", "stem", 1.0))
    m.box((10, 7, 10), (12, 3, 12), cap("mushroom cap", "mushroom stem", "cap"))
    m.box((12, 10, 12), (8, 2, 8), cap("mushroom cap", "mushroom stem", "cap top"))
    written += m.write("coral", "a stem under a red cap")
    m = Model("wild berries")
    for turn in (0, 90):
        m.box((9, 0, 16), (14, 10, 0), bush("berry bush", "berry", turn), (0, turn, 0))
    written += m.write("shrub", "a low bush with red berries")
    # the berries themselves, in hand and slot: no bush (bugs/2026-12-12_09-24-59)
    m = Model("berries")
    for k, (x, y, z) in enumerate([(9, 0, 10), (17, 0, 11), (12, 0, 17), (13, 5.5, 13)]):
        m.box((x, y, z), (6, 6, 6), berry(("berry", k)), (0, 17 * k, 0))
        m.box((x + 2, y + 6, z + 2), (2, 1, 2), rock("berry bush", ("berry leaf", k)), (0, 17 * k, 0))
    written += m.write("coral", "four red berries in a heap", item=0.75)
    # plant fibre (ADR 0147): an item only, cut from grass, ferns and reeds; a bundle of stems, tied
    m = Model("plant fibre")
    for k, (z, t) in enumerate([(13, -14), (15, 2), (17, 16), (19, -4)]):
        m.box((4, 0.5 + k % 2, z), (24, 1, 1), rock("meadow green", ("fibre", k)), (0, t, 0))
    m.box((15, 0, 12), (2, 3, 9), rock("twig", "fibre tie"))
    written += m.write("grass", "a bundle of stems, tied in the middle", item=0.5)
    for name, look in SAMPLES:
        m = Model(name)
        shape, note = ORE[name]
        for k, (x, y, z, sx, sy, sz, turn, paint) in enumerate(shape):
            # half as large again about the cell's middle (ADR 0242: easier to spot from standing height)
            g = [max(1, round(v * SAMPLE_GROW)) for v in (sx, sy, sz)]
            at = (16 + (x + sx / 2 - 16) * SAMPLE_GROW - g[0] / 2, y * SAMPLE_GROW, 16 + (z + sz / 2 - 16) * SAMPLE_GROW - g[2] / 2)
            m.box(at, tuple(g), paint((name, k)), turn)
        written += m.write(look, note, item=0.4)
    return written


if __name__ == "__main__":
    files = make()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
