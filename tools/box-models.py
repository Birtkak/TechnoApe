"""Draws machine models (data/models/*.toml and .png) from a few lines each: painted boxes at 32 px a metre, dark worn metal, palette colours only.

    python tools/box-models.py [name ...]      # draws them, adds them to data/drafts.txt; no name: every one below

A box's paint is made face by face (`Kit.box`), so a model is a list of boxes with a ramp and marks. Same names, same pictures: the noise is seeded by the
model's name. A model redrawn by hand should be taken out of MODELS here.
"""
import math, pathlib, random, sys, tomllib, zlib
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
RAMPS = {}
for c in tomllib.loads((ROOT / "data/palette.toml").read_text(encoding="utf-8"))["colour"]:
    RAMPS.setdefault(c.get("ramp", c["name"]), []).append(tuple(int(c["rgb"][i:i + 2], 16) for i in (1, 3, 5)))
SIDES = ("+x", "-x", "+y", "-y", "+z", "-z")
RUST = "terracotta rich"
RUSTY = ("black ice", "spent uranium rod")  # what glows or is burnt keeps its red specks


class Face:
    """One face's pixels, painted from its top left."""

    rusty = False

    def __init__(self, w, h, rnd):
        self.w, self.h, self.rnd = w, h, rnd
        self.px = [[None] * w for _ in range(h)]

    def set(self, x, y, ramp, i):
        if 0 <= x < self.w and 0 <= y < self.h:
            r = RAMPS[ramp]
            self.px[y][x] = r[max(0, min(len(r) - 1, i))]

    def rect(self, x, y, w, h, ramp, i):
        for b in range(y, y + h):
            for a in range(x, x + w):
                self.set(a, b, ramp, i)

    def metal(self, ramp, i, rust=0.0):
        """A worn plate: patches of light and dark, a lit top edge, a dark foot, dark stains at the edges (`rust`: how many; until 2026-12-26 they
        were specks of rust, which the developer did not want on metal)."""
        rnd = self.rnd
        blot = [(rnd.random() * self.w, rnd.random() * self.h, 1.5 + rnd.random() * 5, rnd.choice((-1, -1, 1))) for _ in range(self.w * self.h // 60 + 1)]
        for y in range(self.h):
            for x in range(self.w):
                d = sum(s for (a, b, r, s) in blot if (x - a) ** 2 + (y - b) ** 2 < r * r)
                k = i + max(-1, min(1, d)) + (rnd.random() < 0.10) - (rnd.random() < 0.12)
                if min(self.w, self.h) > 4:
                    k += (y == 0) - (y == self.h - 1) - (x == self.w - 1)
                self.set(x, y, ramp, k)
                edge = min(x, y, self.w - 1 - x, self.h - 1 - y)
                if rust and rnd.random() < rust * (3.0 if edge < 2 else 0.6) * (1.6 if y > self.h * 0.7 else 0.7):
                    j = rnd.choice((1, 2, 2, 3))
                    self.set(x, y, *((RUST, j) if Face.rusty else (ramp, k - min(j, 2))))

    def frame(self, ramp, i, t=2, rivets=True):
        for x in range(self.w):
            for y in range(self.h):
                e = min(x, y, self.w - 1 - x, self.h - 1 - y)
                if e < t:
                    self.set(x, y, ramp, i + (y == 0 or x == 0) - (y == self.h - 1 or x == self.w - 1) - (self.rnd.random() < 0.15))
                elif e == t:
                    self.set(x, y, ramp, i - 2)
        if rivets:
            for x in range(3, self.w - 3, 6):
                for y in (1, self.h - 2):
                    self.set(x, y, ramp, i + 2)

    def louvres(self, x, y, w, h, ramp, i, step=3):
        for b in range(h):
            self.rect(x, y + b, w, 1, ramp, i + 2 if b % step == 0 else i if b % step == 1 else i - 2)

    def stripes(self, x, y, w, h):
        """The yellow and black of a thing to keep clear of."""
        for b in range(h):
            for a in range(w):
                on = (a + b) // 3 % 2
                self.set(x + a, y + b, "yellow petal rich" if on else "coal lump rich", (3 if self.rnd.random() < 0.85 else 2) if on else 1)

    def seams(self, every, ramp, i):
        for x in range(every, self.w - 1, every):
            self.rect(x, 0, 1, self.h, ramp, i)


class Kit:
    def __init__(self, name, what):
        Face.rusty = name in RUSTY
        self.name, self.what, self.boxes, self.item, self.away = name, what, [], None, False
        self.tool = "tools/box-models.py"
        self.rnd = random.Random(zlib.crc32(name.encode()))
        # the part the boxes drawn from here on are of: "body", or "when ..." (crates/client/src/models.rs `WHEN`)
        self.part, self.parts = "body", []
        # the point a moving part turns about, in pixels (32 a metre)
        self.hinge = {}
        # what follows the boxes in the file: its points and states
        self.tail = ""

    def box(self, at, size, ramp, i, rust=0.0, turn=None, **marks):
        """`marks`: a side's painter by name (front -z, back +z, left -x, right +x, top, foot), `side` the four round it, `every` all six."""
        sx, sy, sz = size
        net = Image.new("RGBA", (2 * (sz + sx), sz + sy), (0, 0, 0, 0))
        at_uv = {"+x": (sz + sx, sz, sz, sy), "-x": (0, sz, sz, sy), "+y": (sz, 0, sx, sz), "-y": (sz + sx, 0, sx, sz), "+z": (sz, sz, sx, sy), "-z": (2 * sz + sx, sz, sx, sy)}
        names = {"-z": "front", "+z": "back", "-x": "left", "+x": "right", "+y": "top", "-y": "foot"}
        for s in SIDES:
            u, v, w, h = at_uv[s]
            f = Face(w, h, self.rnd)
            f.metal(ramp, i + (s == "+y") - (s == "-y"), rust)
            for k in ("every", *(("side",) if s[1] != "y" else ()), names[s]):
                if k in marks:
                    marks[k](f)
            for y in range(h):
                for x in range(w):
                    net.putpixel((u + x, v + y), f.px[y][x] + (255,) if f.px[y][x] else (0, 0, 0, 0))
        self.boxes.append((at, size, turn, net))
        self.parts.append(self.part)

    def drum(self, at, size, axis, ramp, i, n=4, rust=0.0, **marks):
        """A round thing: `n` slabs turned about `axis` (x, y or z) through one middle. `size`: its length on the axis, its width across."""
        long, wide = size
        slab = max(2, round(wide * math.tan(math.pi / (2 * n))))
        k = "xyz".index(axis)
        a, b = [j for j in range(3) if j != k]
        for q in range(n):
            s, p = [0] * 3, list(map(float, at))
            s[k], s[a], s[b] = long, wide, slab
            p[a], p[b] = at[a] - wide / 2, at[b] - slab / 2
            p[k] = at[k] + q * 0.015
            t = [0.0] * 3
            t[k] = 180.0 * q / n
            self.box(p, s, ramp, i, rust, turn=t if q else None, **marks)

    def apart(self):
        """Moves a box whose face lies in another's by a hair: two paintings in one plane flicker (a test holds every model to it)."""
        still = [k for k, b in enumerate(self.boxes) if not b[2]]
        for n, k in enumerate(still):
            at, size = list(map(float, self.boxes[k][0])), self.boxes[k][1]
            for _ in range(40):
                hit = None
                for j in still[:n]:
                    if self.parts[j] != self.parts[k]:
                        continue
                    o, w = self.boxes[j][0], self.boxes[j][1]
                    for a in range(3):
                        laps = all(min(at[c] + size[c], o[c] + w[c]) > max(at[c], o[c]) for c in range(3) if c != a)
                        if laps and (abs(at[a] - o[a]) < 1e-4 or abs(at[a] + size[a] - o[a] - w[a]) < 1e-4):
                            hit = a
                if hit is None:
                    break
                at[hit] += 0.013
            self.boxes[k] = (at, *self.boxes[k][1:])

    def write(self):
        self.apart()
        x = y = row = 0
        place = []
        # (boxes painted alike share their place)
        alike = lambda net: (net.size, net.tobytes())
        nets = {alike(b[3]): b[3] for b in self.boxes}
        for net in sorted(nets.values(), key=lambda n: -n.height):
            if x + net.width > 256:
                x, y, row = 0, y + row, 0
            place.append((alike(net), x, y))
            x, row = x + net.width, max(row, net.height)
        uv = {k: (a, b) for k, a, b in place}
        sheet = Image.new("RGBA", (256, y + row), (0, 0, 0, 0))
        out = [f"# {self.name} (a draft of Claude's, listed in data/drafts.txt; drawn by {self.tool}), painted boxes at 32 px a metre:", f"# {self.what}",
               "colours = []", *([f"item = {self.item}"] if self.item else [])]
        last = None
        for (at, size, turn, net), part in sorted(zip(self.boxes, self.parts), key=lambda b: self.parts.index(b[1])):
            if part != last:
                pivot = [f"pivot = {[round(v / 4, 4) for v in self.hinge[part]]}"] if part in self.hinge else []
                out += ["", "[[part]]", f'name = "{part}"', *pivot, "box = [1, 1, 1]", 'voxels = "."', *(["pivot = [4.0, 4.0, 4.0]", "turn = [0.0, 180.0, 0.0]"] if self.away else [])]
                last = part
            sheet.paste(net, uv[alike(net)])
            out += ["", "[[part.boxes]]", f"at = [{', '.join(str(round(float(v), 3)) for v in at)}]", f"size = {list(size)}"]
            if turn:
                out.append(f"turn = [{', '.join(str(round(v, 3)) for v in turn)}]")
            out.append(f"uv = {list(uv[alike(net)])}")
        # (not `with_suffix`: an alternate's name ends in ".1")
        (ROOT / f"data/models/{self.name}.toml").write_text("\n".join(out) + "\n" + self.tail, encoding="utf-8", newline="\n")
        sheet.save(ROOT / f"data/models/{self.name}.png")
        drafts = ROOT / "data/drafts.txt"
        have = drafts.read_text(encoding="utf-8")
        for e in ("toml", "png"):
            if f"data/models/{self.name}.{e}\n" not in have:
                have += f"data/models/{self.name}.{e}\n"
        drafts.write_text(have, encoding="utf-8", newline="\n")


# The clay moulds' hollows, seen from above, a letter a pixel ("make the moulds look nicer", the developer 2026-12-23): the head cast in each.
HOLLOWS = {
    "pick head": """
......########......
...##############...
..################..
.######.####.######.
#####...####...#####
###.....####.....###
#.......####.......#
........####........""",
    "axe head": """
..............##....
...........######...
..###....########...
..################..
..################..
..################..
..################..
..###....########...
...........######...
..............##....""",
    "shovel head": """
......########......
......###########...
......#############.
.###################
.###################
.###################
.###################
......#############.
......###########...
......########......""",
    "knife blade": """
......########......
......###########...
.##################.
.###################
.###################
......#############.""",
    "hammer head": """
..################..
..################..
..######....######..
..######....######..
..######....######..
..######....######..
..################..
..################..""",
    "saw blade": """
.###################
.###################
.###################
.###################
.###################
.##..##..##..##..##.
.#...#...#...#...#..""",
    "hoe head": """
.##############.....
.#################..
.#################..
.#################..
...........########.
...........########.
............########
............########""",
}


def mould(name, raw):
    """A clay slab, its corners off, hollowed to the shape: the floor of the hollow is a lower slab, the land round it upright pieces."""
    W, D, FLOOR, TOP = 24, 16, 3, 6
    clay, k0 = ("clay", 2) if raw else ("terracotta rich", 4)

    def draw(k):
        rnd, rows = k.rnd, HOLLOWS[name].strip("\n").split("\n")
        z0 = (D - len(rows)) // 2
        hollow = {(x + 2, z + z0) for z, r in enumerate(rows) for x, c in enumerate(r) if c == "#"}
        slab = {(x, z) for x in range(W) for z in range(D) if (x in (0, W - 1)) + (z in (0, D - 1)) < 2}
        speck = {(x, y, z): (rnd.random() < 0.12) - (rnd.random() < 0.12) for x in range(W) for y in range(TOP) for z in range(D)}

        def shade(side, x, y, z):
            if side == "-y":
                return clay, 0
            i = k0 + speck[x, y, z]
            if side != "+y":
                return clay, i - 1 - (y < FLOOR) + (y == TOP - 1)
            if y < FLOOR:
                # the hollow: dark, soot in a fired one; its far edges lie in the wall's shade
                return clay, max(0, k0 - 3 + ((x, z + 1) not in hollow) - ((x, z - 1) not in hollow))
            by = lambda a, b: (x + a, z + b) in hollow
            rim = (x, z + 1) not in slab or (x + 1, z) not in slab
            # (a pressed lip all round the hollow, brightest where it looks at the light: the shape is read from it in a slot)
            if any(by(a, b) for a in (-1, 0, 1) for b in (-1, 0, 1)):
                return clay, k0 + 2 + (by(0, -1) or by(-1, 0))
            return clay, i - rim

        def pieces(cells):
            left = set(cells)
            while left:
                x, z = min(left, key=lambda c: (c[1], c[0]))
                w = d = 1
                while (x + w, z) in left:
                    w += 1
                while all((x + a, z + d) in left for a in range(w)):
                    d += 1
                left -= {(x + a, z + b) for a in range(w) for b in range(d)}
                yield x, z, w, d

        for cells, y0, sy in ((slab, 0, FLOOR), (slab - hollow, FLOOR, TOP - FLOOR)):
            for x, z, sx, sz in pieces(cells):
                net = Image.new("RGBA", (2 * (sz + sx), sz + sy), (0, 0, 0, 0))
                # (each face's pixel by where it lies, as `engine::models::Bx::rects` lays the net)
                for (u, v, w, h), side, at in (
                    ((sz + sx, sz, sz, sy), "+x", lambda a, b: (sx - 1, sy - 1 - b, sz - 1 - a)),
                    ((0, sz, sz, sy), "-x", lambda a, b: (0, sy - 1 - b, a)),
                    ((sz, 0, sx, sz), "+y", lambda a, b: (a, sy - 1, b)),
                    ((sz + sx, 0, sx, sz), "-y", lambda a, b: (a, 0, b)),
                    ((sz, sz, sx, sy), "+z", lambda a, b: (a, sy - 1 - b, sz - 1)),
                    ((2 * sz + sx, sz, sx, sy), "-z", lambda a, b: (sx - 1 - a, sy - 1 - b, 0)),
                ):
                    for b in range(h):
                        for a in range(w):
                            p = at(a, b)
                            ramp, i = shade(side, x + p[0], y0 + p[1], z + p[2])
                            r = RAMPS[ramp]
                            net.putpixel((u + a, v + b), r[max(0, min(len(r) - 1, i))] + (255,))
                k.boxes.append(((4 + x, y0, 8 + z), (sx, sy, sz), None, net))
                k.parts.append(k.part)
        k.item = 0.36

    return draw


IRON, STEEL, LEAD, DARK, COPPER = "wrought iron rich", "steel rich", "lead", "coal lump rich", "copper"
frame = lambda ramp, i, t=2: lambda f: f.frame(ramp, i, t)


def dial(k, x, y, z, w=6):
    """A gauge on the front: a brass rim, a pale face, a needle."""
    k.box((x, y, z), (w, w, 2), "bronze rich", 4)
    k.box((x + 1, y + 1, z - 0.4), (w - 2, w - 2, 1), "glint rich", 5, front=lambda f: (f.rect(f.w // 2, 1, 1, f.h // 2, "coal lump rich", 1), f.set(f.w // 2 + 1, 1, "red petal rich", 4)))


def lamp(k, x, y, z, ramp, i):
    k.box((x, y, z), (2, 2, 1), ramp, i)


def diesel(k):
    paint = "acid rich"
    k.box((1, 0, 1), (30, 4, 30), DARK, 2)
    k.box((2.5, 3.5, 7), (27, 17, 18), IRON, 3, 0.04, side=lambda f: (f.seams(7, IRON, 1), f.rect(0, 9, f.w, 1, IRON, 1)))
    for q in range(4):
        k.box((4 + q * 6.2, 20.1, 9.2), (5, 4, 13), IRON, 4, 0.05, top=lambda f: f.rect(1, 2, f.w - 2, f.h - 4, IRON, 2))
    k.box((1.6, 4.3, 3.4), (28, 11, 3), paint, 3, 0.03, front=lambda f: f.louvres(3, 2, 22, 7, DARK, 2))
    k.box((1.7, 4.2, 25.6), (28, 11, 3), paint, 3, 0.03, back=lambda f: f.louvres(3, 2, 22, 7, DARK, 2))
    k.box((0.4, 4.1, 5.8), (3, 21, 20), paint, 3, 0.03, left=lambda f: f.louvres(2, 2, 16, 17, DARK, 2, 2))
    k.drum((28.2, 13, 16), (3, 14), "x", COPPER, 1, right=lambda f: f.louvres(0, 0, f.w, f.h, DARK, 3))
    k.box((6.1, 22.5, 14.4), (3, 9, 3), RUST, 2, 0.1)
    k.box((5.6, 30.9, 14), (4, 1, 4), DARK, 1)
    k.box((18, 24.6, 11), (10, 5, 9), "red petal rich", 2, 0.04)
    k.box((21.6, 29.3, 14), (3, 2, 3), "bronze rich", 4)
    k.box((19, 5.2, 1.6), (9, 9, 2), DARK, 3, front=frame(DARK, 3, 1))
    dial(k, 20, 7.5, 0.4, 5)
    lamp(k, 25.6, 10.5, 0.9, "glaze green rich", 6)
    lamp(k, 25.6, 7.1, 0.9, "red petal rich", 4)


def steam(lit):
    def draw(k):
        k.box((0, 0, 0), (32, 32, 32), IRON, 3, 0.03, every=frame(IRON, 4))
        # the firebox door, with its bars of light when the plant stands
        k.box((3.2, 3, -1.6), (18, 14, 2), DARK, 2, 0.05, front=lambda f: (f.frame(DARK, 4, 2, False),))
        glow = ("ember rich", 5) if lit else (DARK, 0)
        for q in range(4):
            k.box((6.2, 5.2 + q * 2.6, -2), (12, 1, 1), *glow)
        k.box((2.3, 5, -2.4), (2, 3, 2), "bronze rich", 3)
        k.box((2.35, 12, -2.35), (2, 3, 2), "bronze rich", 3)
        k.box((19.4, 9, -3), (1, 5, 2), "bronze rich", 5)
        # the drum's end above it, riveted, and its pipe down to the pump
        k.drum((11.5, 24, -2.2), (3, 12), "z", STEEL, 3, 4, 0.02)
        k.drum((11.5, 24, -3), (2, 5), "z", COPPER, 2, 3)
        k.box((23.6, 2, -2.2), (4, 28, 3), COPPER, 1, side=lambda f: [f.rect(0, y, f.w, 2, "bronze rich", 3) for y in (4, 13, 22)])
        k.box((21.4, 14.4, -3.3), (8, 7, 4), DARK, 3)
        dial(k, 22.4, 15, -4.6, 6)
        k.box((22.7, 4.6, -3.1), (6, 6, 3), "red petal rich", 2, 0.05)
        lamp(k, 29.2, 27.4, -0.8, "glaze green rich" if lit else "red petal rich", 6 if lit else 3)
    return draw


def reactor(lit):
    def draw(k):
        k.box((0, 0, 0), (32, 32, 32), "alumina rich", 3, 0.006, every=frame(LEAD, 2, 3))
        k.box((4, 3.6, -1.4), (24, 25, 2), LEAD, 1, front=lambda f: (f.stripes(0, 0, f.w, 3), f.stripes(0, f.h - 3, f.w, 3)))
        # the hatch the rods go through: a thick round plug with its wheel
        k.drum((16, 16.4, -3.6), (3, 16), "z", STEEL, 4, 4)
        k.drum((16, 16.4, -4.6), (2, 9), "z", LEAD, 2, 4)
        k.box((9.5, 15.7, -5.8), (13, 1, 1), "yellow petal rich", 3)
        k.box((15.4, 9.9, -5.75), (1, 13, 1), "yellow petal rich", 3)
        k.box((14.9, 15.2, -6.3), (2, 2, 2), DARK, 2)
        for x, y in ((5.4, 7.3), (24.5, 7.3), (5.4, 23.2), (24.5, 23.2)):
            k.box((x, y, -2.2), (2, 2, 2), STEEL, 6)
        # a slit of thick glass each side: blue once it runs
        glow = ("indigo rich", 6) if lit else ("indigo rich", 1)
        k.box((5.1, 12, -1.9), (2, 8, 1), *glow)
        k.box((25, 12, -1.9), (2, 8, 1), *glow)
        k.box((12.7, 29.4, -0.9), (7, 2, 1), DARK, 1)
        for q in range(3):
            lamp(k, 13 + q * 2.2, 29.45, -1.3, ("glaze green rich", "yellow petal rich", "red petal rich")[q], (6, 2, 1)[q] if lit else (1, 1, 4)[q])
    return draw


def rack(k):
    k.box((0, 0, 0), (32, 3, 32), DARK, 2)
    k.box((0.1, 29, 0.1), (32, 3, 32), DARK, 3)
    for x in (0.2, 28.9):
        for z in (0.2, 28.9):
            k.box((x, 2.5, z), (3, 27, 3), IRON, 3, 0.05)
    k.box((1, 15, 1), (30, 1, 30), IRON, 3)
    for sh, y in enumerate((3.1, 16.1)):
        for q in range(3):
            x = 2.6 + q * 9.1
            k.box((x, y, 2.4), (8, 9, 27), "bakelite rich", 1 + q % 2, side=lambda f: (f.rect(0, 2, f.w, 1, "bakelite rich", 4), f.rect(2, 4, max(1, f.w - 4), 3, "acid rich", 4)))
            for z in (5.2, 23.4):
                k.box((x + 2.5, y + 8.7, z), (3, 2, 3), LEAD, 3)
        k.box((4.1, y + 10.2, 6), (24, 1, 1), COPPER, 2)
        k.box((4.1, y + 10.25, 24.2), (24, 1, 1), COPPER, 2)
    k.box((11.5, 12.6, -0.6), (9, 6, 2), DARK, 3, front=frame(DARK, 4, 1))
    for q in range(4):
        lamp(k, 12.4 + q * 2, 14.4, -1.1, "glaze green rich", 6 if q < 3 else 2)


def transformer(k):
    paint = "verdigris rich"
    k.box((2, 0, 2), (28, 2, 28), DARK, 2)
    k.box((6, 1.6, 5), (20, 19, 22), STEEL, 1, 0.04, side=lambda f: f.rect(0, 2, f.w, 1, STEEL, 0))
    for q in range(7):  # the oil's cooling fins
        k.box((2.2, 3, 5.6 + q * 3.1), (4, 15, 1), STEEL, 2, 0.05)
        k.box((25.8, 3, 5.6 + q * 3.1), (4, 15, 1), STEEL, 2, 0.05)
    k.box((5.2, 20.2, 4.2), (22, 2, 24), STEEL, 3, 0.03)
    for q in range(3):  # three porcelain bushings
        x = 7.4 + q * 6.4
        k.box((x, 22, 8.2), (4, 6, 4), "terracotta rich", 3)
        for j in range(3):
            k.box((x - 1, 22.6 + j * 2, 7.2), (6, 1, 6), "terracotta rich", 4)
        k.box((x + 1, 27.6, 9.2), (2, 4, 2), COPPER, 2)
    k.drum((7, 25.6, 21.5), (18, 6), "x", STEEL, 2, 3, 0.03)
    k.box((9, 21.8, 20.6), (2, 3, 2), IRON, 4)
    k.box((10.5, 7, 3.6), (11, 8, 2), "yellow petal rich", 3, front=lambda f: (f.frame(DARK, 1, 1, False), [f.set(5 + (y > 3) - (y % 3 == 0), y, DARK, 1) for y in range(2, 6)]))
    _ = paint


def rtg(k):
    k.box((5, 0, 5), (22, 2, 22), DARK, 3)
    k.drum((16, 1.8, 16), (25, 12), "y", IRON, 2, 4)
    for q in range(8):  # its fins, all round
        a = 45.0 * q
        r = math.radians(a)
        cx, cz = 16 + 9 * math.cos(r), 16 - 9 * math.sin(r)
        k.box((cx - 4, 3.4 + q * 0.013, cz - 0.5), (8, 21, 1), DARK, 4 - q % 2, turn=[0.0, a, 0.0] if q else None, every=lambda f: f.rect(0, 0, f.w, 1, "ember rich", 2) if f.h > 1 else None)
    k.drum((16, 26.4, 16), (2, 15), "y", LEAD, 2, 4)
    k.drum((16, 28, 16), (2, 6), "y", "ember rich", 3, 3)
    k.box((12.5, 6, 4.4), (7, 7, 5), DARK, 2, front=lambda f: f.stripes(0, 0, f.w, f.h))
    k.box((13.7, 7.2, 4), (5, 5, 1), "yellow petal rich", 3, front=lambda f: [f.set(x, y, DARK, 0) for x, y in ((2, 2), (1, 0), (3, 0), (0, 1), (4, 1), (2, 4), (1, 4), (3, 4))])


def quarry(k):
    k.away = True  # (it faces the look: its wheel away from who set it down)
    paint = "acid rich"
    for x in (1.1, 25.1):
        k.box((x, 0, 0), (6, 5, 32), DARK, 2, 0.02, side=lambda f: [f.rect(q, 1, 1, 3, DARK, 4) for q in range(1, f.w, 3)])
    k.box((4, 4.6, 8), (24, 6, 22), IRON, 3, 0.05, side=lambda f: f.rect(0, 2, f.w, 1, IRON, 1))
    k.box((5.2, 10.4, 14.3), (22, 14, 16), paint, 3, 0.03, side=lambda f: f.louvres(3, 4, max(1, f.w - 6), 7, DARK, 2), back=lambda f: f.frame(paint, 3, 1))
    k.box((6.4, 24.2, 16), (9, 5, 9), DARK, 3, 0.03, front=lambda f: f.rect(1, 1, 7, 3, "indigo rich", 4), left=lambda f: f.rect(1, 1, 7, 3, "indigo rich", 4))
    k.box((21, 24.1, 20), (3, 7, 3), RUST, 2, 0.1)
    # the boom and the bucket wheel at its end
    for x in (12.2, 17.8):
        k.box((x, 15.6, -9), (2, 4, 25), paint, 4, 0.05, side=lambda f: [f.rect(q, 1, 2, 2, DARK, 1) for q in range(2, f.w, 5)])
    k.drum((14.4, 14.3, -9.5), (3, 21), "x", IRON, 3, 5, 0.04)
    k.drum((13.9, 14.3, -9.5), (4, 7), "x", paint, 3, 3)
    for q in range(8):
        a = math.radians(45 * q + 10)
        k.box((13, 14.3 + 11 * math.sin(a) - 1.5, -9.5 + 11 * math.cos(a) - 2), (6, 3, 4), STEEL, 4, 0.04, turn=[-45.0 * q - 10, 0.0, 0.0])


def borer(k):
    k.away = True
    k.box((3, 0, 4), (26, 4, 28), DARK, 2, 0.03)
    k.drum((16, 16, 4), (26, 25), "z", IRON, 3, 5, 0.04, side=lambda f: [f.rect(q, 0, 1, f.h, IRON, 1) for q in range(6, f.w, 8)])
    k.box((9.5, 8.6, 29.4), (13, 14, 2), DARK, 3, back=lambda f: (f.frame(DARK, 4, 1), f.rect(3, 3, 7, 4, "glaze green rich", 5), f.rect(3, 9, 3, 2, "red petal rich", 4), f.rect(7, 9, 3, 2, "yellow petal rich", 4)))
    k.drum((16, 16, 1.4), (4, 34), "z", "acid rich", 3, 6, 0.02)
    k.drum((16, 16, -4.2), (6, 40), "z", STEEL, 2, 6, 0.04)
    k.drum((16, 16, -7.8), (4, 12), "z", LEAD, 1, 4)
    # rows of teeth, a diamond in each
    for ring, n in ((10, 6), (16, 9)):
        for q in range(n):
            a = 2 * math.pi * q / n + ring
            k.box((16 + ring * math.cos(a) - 1.5, 16 + ring * math.sin(a) - 1.5, -6.3 - 0.01 * q), (3, 3, 3), IRON, 5)
            k.box((16 + ring * math.cos(a) - 0.5, 16 + ring * math.sin(a) - 0.5, -7 - 0.01 * q), (1, 1, 1), "indigo rich", 7)


def elevator(k):
    for x in (0.2, 28.8):
        for z in (0.2, 28.8):
            k.box((x, 0, z), (3, 32, 3), IRON, 3, 0.05)
    for y in (0.05, 28.95):
        for a, s in (((3, y, 0.5), (26, 3, 2)), ((3, y, 29.5), (26, 3, 2)), ((0.5, y, 3), (2, 3, 26)), ((29.5, y, 3), (2, 3, 26))):
            k.box(a, s, "acid rich", 3, 0.03)
    # the chain, buckets up one side and down the other
    for x in (14.1, 16.9):
        k.box((x, 0, 9.2), (1, 32, 1), DARK, 4)
        k.box((x, 0, 21.8), (1, 32, 1), DARK, 4)
    for q in range(4):
        k.box((9, 1.4 + q * 8, 4.2), (14, 5, 5), STEEL, 4, 0.05, top=lambda f: f.rect(1, 1, f.w - 2, f.h - 2, DARK, 1))
        k.box((9, 3.3 + q * 8, 22.8), (14, 5, 5), STEEL, 3, 0.05, foot=lambda f: f.rect(1, 1, f.w - 2, f.h - 2, DARK, 1))


def silo(k):
    for x in (3.5, 25.5):
        for z in (3.5, 25.5):
            k.box((x, 0, z), (3, 7, 3), IRON, 3, 0.04)
    k.drum((16, 4.6, 16), (25, 30), "y", STEEL, 4, 6, 0.012, side=lambda f: [f.rect(0, y, f.w, 1, STEEL, 2) for y in (6, 13, 20)])
    k.drum((16, 1.6, 16), (3, 16), "y", IRON, 2, 4)
    k.drum((16, 29.4, 16), (2, 23), "y", IRON, 3, 4)
    for q in range(4):  # a slit of glass on each side, grain-dark behind it
        a = math.radians(90 * q)
        k.box((16 + 15 * math.cos(a) - 1.5, 9, 16 - 15 * math.sin(a) - 1.5), (3, 17, 3), "indigo rich", 3, turn=[0.0, 90.0 * q, 0.0] if q else None, side=lambda f: [f.rect(0, y, 1, 1, "glint rich", 6) for y in range(1, f.h, 4)])


def tanker(k):
    """A white tank with an orange band between a grey engine end and a docking collar, as a spacecraft's service module."""
    k.item = 0.5
    k.drum((16, 6, 16), (17, 16), "y", "glint rich", 5, 6, side=lambda f: [f.rect(0, y, f.w, h, r, i) for y, h, r, i in ((2, 1, STEEL, 3), (7, 3, "ember rich", 4), (14, 1, STEEL, 3))])
    k.drum((16, 3, 16), (3, 12), "y", IRON, 3, 6)
    k.drum((16, 0, 16), (3, 7), "y", DARK, 2, 4)
    k.drum((16, 23, 16), (2, 12), "y", STEEL, 5, 6)
    k.drum((16, 25, 16), (3, 8), "y", IRON, 4, 6, side=lambda f: f.rect(0, 0, f.w, 1, "acid rich", 5))


CLAY = "broadleaf bark rich"


def courses(*joints, soot=0, open=()):
    """Clay bricks 8 px high in pale mortar, a row for each entry of `joints` from the top: where its upright joints are. `soot`: how far down the smoke
    has stained it. `open`: the ends (0 the left, 1 the right) where the brick runs on into the next box, with no mortar."""
    def paint(f):
        rnd = f.rnd
        for row, at in enumerate(joints):
            y, ends = row * 8, [-1 if 0 in open else 0, *at, f.w if 1 in open else f.w - 1]
            for a, b in zip(ends, ends[1:]):
                tone = 4 if open else rnd.choice((3, 4, 4))
                for q in range(1, 8):
                    for x in range(a, b + 1):
                        # (fired unevenly: streaks along the brick, its top edge worn light and its foot in shade)
                        i = tone + (q == 1) - (q == 7) - (x == b - 1) + (rnd.random() < 0.10) - (rnd.random() < 0.20)
                        f.set(x, y + q, CLAY, i - (rnd.random() < (soot - y - q) / 8))
            for x in range(f.w):
                f.set(x, y, "clay", 2 - (rnd.random() < 0.35) - (y < soot))
            for x in ends:
                for q in range(1, 8):
                    f.set(x, y + q, "clay", 2 - (rnd.random() < 0.35) - (y + q < soot))
    return paint


def embers(f):
    for y in range(f.h):
        for x in range(f.w):
            f.set(x, y, "ember rich", f.rnd.choice((2, 3, 4, 5, 6, 6, 7)))
    for _ in range(f.w * f.h // 14):  # (coals not yet caught)
        f.rect(f.rnd.randrange(f.w), f.rnd.randrange(f.h), 2, 1, "coal lump rich", 1)


def bloomery(k):
    """Six courses of clay brick: four as wide as the block, two drawn in over them, a tapping hole at the foot (-z) and the throat open."""
    rim = lambda f: f.metal(CLAY, 2)
    burnt = lambda f: f.metal(CLAY, 0)
    split, half = (8, 24), (16,)
    # the foot: a pier either side of the hole, the back between them
    for x, inner in ((0, "right"), (20, "left")):
        outer = "left" if x == 0 else "right"
        k.box((x, 0, 0), (12, 8, 32), CLAY, 1, front=courses(()), back=courses(()), **{outer: courses(half), inner: burnt})
    k.box((12, 0, 14), (8, 8, 18), CLAY, 1, front=burnt, back=courses(()))
    k.box((12, 0, 3), (8, 1, 11), "coal lump rich", 1)
    k.box((0, 8, 0), (32, 24, 32), CLAY, 1, side=courses(split, half, split), top=rim, foot=burnt)
    k.box((2, 32, 2), (28, 8, 28), CLAY, 1, side=courses((14,)), top=rim)
    # the mouth: four walls round the charcoal
    sooty = lambda *joints, **ends: courses(joints, soot=4, **ends)
    k.box((4, 40, 4), (24, 8, 5), CLAY, 1, front=sooty(), back=burnt, left=sooty(open=(1,)), right=sooty(open=(0,)), top=rim)
    k.box((4, 40, 23), (24, 8, 5), CLAY, 1, back=sooty(), front=burnt, left=sooty(open=(0,)), right=sooty(open=(1,)), top=rim)
    k.box((4, 40, 9), (5, 8, 14), CLAY, 1, left=sooty(7, open=(0, 1)), right=burnt, top=rim)
    k.box((23, 40, 9), (5, 8, 14), CLAY, 1, right=sooty(7, open=(0, 1)), left=burnt, top=rim)
    k.box((9, 40, 9), (14, 5, 14), "coal lump rich", 1)
    # its fire, seen while it burns
    k.part = "glow fire"
    k.box((12.2, 0.4, 3.2), (7, 1, 10), "ember rich", 5, every=embers)
    k.box((12.2, 1, 13.6), (7, 6, 1), "ember rich", 5, every=embers)
    k.box((9.5, 44.4, 9.5), (13, 1, 13), "ember rich", 5, every=embers)
    k.tail = """
# the throat's charcoal, and over it (ADR 0050)
[[point]]
name = "flame"
part = "body"
at = [4, 11.6, 4]

[[point]]
name = "chimney"
part = "body"
at = [4, 12.5, 4]

# working: a fire in the throat and smoke over it, it roars and glows warm
[[state]]
name = "working"
effects = [{ effect = "fire", point = "flame" }, { effect = "smoke", point = "chimney" }]
sound = "furnace.burn"
light = { point = "flame", colour = "lamp", strength = 1.0 }
"""


def auto(on):
    def draw(k):
        k.box((4, 4, 30.4), (24, 24, 1), DARK, 1)
        k.box((5, 5, 27.3), (22, 22, 4), "alumina rich", 2, front=lambda f: (f.frame(DARK, 3, 1, False), f.rect(4, 11, 14, 8, DARK, 2)))
        k.box((7.5, 20.6, 26.1), (4, 4, 2), *(("glaze green rich", 7) if on else ("glaze green rich", 1)))
        k.box((20.5, 20.6, 26.1), (4, 4, 2), *(("red petal rich", 1) if on else ("red petal rich", 5)))
        k.box((14, 19.6 if on else 21.4, 25.6), (4, 4, 3), "bronze rich", 4)
        for x in (7, 23):
            k.box((x, 1.2, 28.3), (2, 4, 2), COPPER, 2)
            k.box((x, 26.4, 28.3), (2, 4, 2), COPPER, 2)
    return draw


def funnel(fills):
    """Its back (+z) to the chest: wide where things go in, narrow where they come out, a yellow arrow on its sides and top that points the way.
    On a belt it stands low on it ("link-y"); in line with one, on a post, its throat at the belt's top."""
    wood = "bench wood rich"

    def arrow(along):
        """`along`: the side's pixels run towards +z from its left."""
        def paint(f):
            f.frame(wood, 2, 1, False)
            right = along == fills
            mid = f.h // 2
            for x in range(3, f.w - 3):
                f.rect(x, mid - 1, 1, 2, "acid rich", 5)
            for q in range(4):
                x = f.w - 3 - q if right else 2 + q
                f.rect(x, mid - 1 - q, 1, 2 + 2 * q, "acid rich", 5)
        return paint

    def down(f):
        f.frame(wood, 2, 1, False)
        f.rect(f.w // 2 - 1, 3, 2, f.h - 6, "acid rich", 5)
        for q in range(4):  # (the top's rows run from -z)
            y = f.h - 3 - q if fills else 2 + q
            f.rect(f.w // 2 - 1 - q, y, 2 + 2 * q, 1, "acid rich", 5)

    def hole(f):
        f.frame(COPPER, 3, 2, False)
        f.rect(2, 2, f.w - 4, f.h - 4, DARK, 0)

    def throat(k, y, line):
        # the steps from the front (-z) to the back: (z, depth, width, height)
        steps = [(1, 7, 26, 21), (8, 7, 20, 17), (15, 7, 14, 13), (22, 6, 10, 10)] if fills else [(4, 6, 10, 10), (10, 7, 14, 13), (17, 7, 20, 17), (24, 5, 26, 21)]
        for q, (z, d, w, h) in enumerate(steps):
            # (in line the top is the belt's, so the steps hang from it)
            foot = y + (21 - h if line else 0)
            k.box((16 - w / 2, foot, z), (w, h, d), COPPER, 3 - q % 2, 0, front=hole if q == 0 else (lambda f: None))
        k.box((5, y - 0.15, 27.5) if fills else (2, y - 0.2, 28.4), (22, 18, 4) if fills else (28, 23, 3), wood, 3, back=lambda f: f.rect(5, 4, f.w - 10, f.h - 8, DARK, 0))

    def draw(k):
        k.part = "link-y"
        throat(k, 1, False)
        for x in (0.6, 29.4):
            k.box((x, 0, 4), (2, 10, 25), wood, 3, left=arrow(True), right=arrow(False))
        k.box((11, 21.6, 5), (10, 1, 22), wood, 3, top=down)
        k.box((14.5, 9, 9 if not fills else 20), (3, 13, 3), wood, 2)
        k.part = "when -y !+z"  # (over to a chest a block lower)
        k.box((8, -7, 31), (16, 14, 9), COPPER, 2)
        k.part = "open-y"
        throat(k, 10, True)
        for x in (0.6, 29.4):
            k.box((x, 0, 4), (2, 12, 25), wood, 3, left=arrow(True), right=arrow(False))
        k.box((2, 0.1, 6), (28, 3, 4), wood, 2)
        k.box((2, 0.1, 22), (28, 3, 4), wood, 2)
        k.box((11, 31.05, 5), (10, 1, 22), wood, 3, top=down)
    return draw


def tunnel(out):
    """An end of a belt tunnel; its belt runs to +z: down from the front edge into the dark under a lid, or up out of it."""
    z = lambda a, long: 32 - a - long if out else a

    def rubber(f):
        for y in range(2, f.h, 5):
            f.rect(1, y, f.w - 2, 1, "acid rich", 3)

    def plate(f):  # (flat, as the conveyor's casing beside it)
        f.rect(0, 0, f.w, f.h, "boiler casing", 1)
        f.frame("boiler casing", 2, 2, False)
        f.rect(0, f.h - 3, f.w, 3, DARK, 1)
        for x in (4, f.w - 6):
            for y in (4, f.h - 9):
                f.rect(x, y, 2, 2, "bronze rich", 4)

    def lid(f):
        f.rect(0, 0, f.w, f.h, DARK, 3)
        f.frame("boiler casing", 2, 1, False)
        mid = f.w // 2
        for q in range(5):  # (the top's rows run from -z, and the arrow points where the belt goes)
            f.rect(mid - 1 - q, f.h - 5 - q, 2, 2, "acid rich", 5)
            f.rect(mid - 1 + q, f.h - 5 - q, 2, 2, "acid rich", 5)

    def draw(k):
        k.box((2.5, 0, 0.3), (27, 2, 31), IRON, 2, 0.04)
        for x in (0, 29):
            k.box((x, 0, z(0, 32)), (3, 32, 32), "boiler casing", 2, left=plate, right=plate)
        k.box((3, 2, z(17, 15)), (26, 24, 15), "coal lump rich", 0)
        k.box((2.6, 25.8, z(14, 18)), (27, 6, 18), "boiler casing", 1, top=lid, **{"back" if out else "front": lambda f: f.stripes(0, 0, f.w, f.h)})
        k.box((3.2, 18.9, z(-3.2, 27)), (25, 3, 27), "chip rich", 1, turn=[-43.5 if out else 43.5, 0.0, 0.0], top=rubber)
    return draw


def track(stop):
    """A rail that runs by wire: a cart goes to +z, where the arrows point."""
    def arrow(f):
        f.frame(DARK, 3, 1)
        for y in (4, 12, 20):
            for q in range(4):
                f.rect(5 - q, y + q, 1, 2, "acid rich", 5)
                f.rect(6 + q, y + q, 1, 2, "acid rich", 5)

    def coil(f):
        for y in range(1, f.h, 2):
            f.rect(1, y, f.w - 2, 1, COPPER, 4)

    def draw(k):
        for z in (2, 10, 18, 26):
            k.box((3, 0, z), (26, 2, 4), IRON, 2, 0.06)
        for x in (6, 24):
            k.box((x, 2, 0), (2, 3, 32), STEEL, 4, 0.02)
        if stop:
            k.box((10, 1.5, 3), (12, 2, 26), DARK, 2, top=arrow)
            for x in (1.2, 28.8):  # a lamp post at each side of where the cart stands
                k.box((x - 0.6, 0, 14), (3, 7, 4), "acid rich", 3, 0.03, top=lambda f: f.rect(0, 1, 3, 2, "glaze green rich", 7))
        else:
            for q, z in enumerate((3, 12.5, 22)):
                k.box((10, 1.4, z), (12, 3, 7), COPPER, 2, top=coil)
                k.box((13.5, 1.9, z + 1.5), (5, 3, 4), DARK, 3)
            k.box((9, 0.5, 1), (14, 1, 30), DARK, 1)
    return draw


def bit(k):
    k.item = 0.45
    k.drum((4, 5, 16), (12, 5), "x", STEEL, 4, 3)
    k.drum((15.9, 5, 16), (6, 9), "x", IRON, 3, 4)
    k.drum((21.8, 5, 16), (3, 7), "x", "indigo rich", 6, 4)
    k.drum((24.7, 5, 16), (2, 3), "x", "indigo rich", 7, 3)


def stones(k):
    k.item = 0.35
    for x, y, z, w in ((10, 0, 11, 6), (17.2, 0, 13.1, 5), (12.3, 0, 18.4, 5), (13.6, 4.7, 14.2, 4), (20.4, 0, 19.7, 4)):
        k.box((x, y, z), (w, w - 1, w), "indigo rich", 6, turn=[0.0, 13.0 * x % 80, 0.0], every=lambda f: (f.rect(0, 0, f.w, 1, "indigo rich", 7), f.set(1, 1, "glint rich", 7)))


def button(k):
    k.item = 0.4
    k.drum((16, 0, 16), (6, 14), "y", "pitchblende pebble rich", 3)
    k.drum((16, 5.8, 16), (1, 10), "y", "glaze green rich", 5)


def pellets(k):
    k.item = 0.35
    for x, z, h in ((10.5, 11, 6), (20.7, 12.3, 6), (12.4, 20.6, 6), (21.4, 21.2, 6)):
        k.drum((x, 0, z), (h, 8), "y", DARK, 3, 3)
        k.drum((x, h - 0.1, z), (1, 5), "y", DARK, 5, 3)


def rod(spent):
    def draw(k):
        k.item = 0.5
        ramp = "pitchblende pebble rich" if spent else STEEL
        for q, (y, z) in enumerate(((3, 12.5), (3, 19.5), (9, 16))):
            k.drum((4 + q * 0.1, y, z), (24, 5), "x", ramp, 3 if spent else 5, 3, 0.08 if spent else 0.0)
        for x in (3, 14.4, 26):
            k.box((x, 0.2, 9.4), (3, 12, 13), "bronze rich" if not spent else IRON, 3)
    return draw


def plutonium(k):
    k.item = 0.35
    k.box((8, 0, 8), (16, 3, 16), LEAD, 1, side=lambda f: f.stripes(0, 0, f.w, f.h))
    k.drum((16, 2.9, 16), (6, 9), "y", "ember rich", 3)
    k.drum((16, 8.8, 16), (1, 6), "y", "ember rich", 6, 3)


def tank(k):
    """One block of a fuel tank of any size and shape: each quarter of it is a quarter of a drum where both its sides are open, a flat wall where one
    is, and what shows of its rims, glass and valve only where the whole tank ends. Drawn inside its cell, its faces inside the tank left out."""
    white, rim = "glint rich", "boiler casing"
    sides = {0: "+x", 4: "-z", 8: "-x", 12: "+z"}

    def plain(ramp, i, seen, seam=False, lit=False, lid=None):
        # one colour, so its pixels are drawn as one rectangle; `seen` its painted sides, the rest left out
        def of(side):
            def paint(f):
                if side not in seen:
                    f.px = [[None] * f.w for _ in range(f.h)]
                    return
                f.rect(0, 0, f.w, f.h, *(lid if lid and side == "top" else (ramp, i)))
                if side not in ("top", "foot"):
                    f.rect(0, f.h - 1, f.w, 1, ramp, i - (lit or seam))
                    f.rect(0, 0, f.w, 1, ramp, i + lit)
            return paint
        return {s: of(s) for s in ("front", "back", "left", "right", "top", "foot")}

    def ring(y, h, r, ramp, i, seen, when, **how):
        """A slice of the tank `h` high from `y`, its wall `r` from the middle."""
        ends = [s for s in ("top", "foot") if s in seen]
        for q in range(16):
            a = math.radians(22.5 * q)
            # (a flat side's facet lies a hair inside the wall it is part of)
            m = r - 7.5 - (0.03 if q % 4 == 0 else 0.0)
            k.part = f"when !{sides[q]}" if q % 4 == 0 else f"when !{sides[q // 4 * 4]} !{sides[(q // 4 * 4 + 4) % 16]}"
            k.part += when
            k.box((16 + m * math.cos(a) - 7.5, y + (q % 8) * 0.004, 16 - m * math.sin(a) - 3), (15, h, 6), ramp, i, turn=[0.0, 22.5 * q, 0.0] if q else None, **plain(ramp, i, ["right", *ends], **how))
        for x in (0, 1):
            for z in (0, 1):
                sx, sz = "-+"[x] + "x", "-+"[z] + "z"
                out = [("left", "right")[x], ("front", "back")[z]]
                for ox, oz in ((1, 0), (0, 1), (0, 0)):
                    # (its corner: at the wall on an open side, at the cell's edge on a joined one)
                    at = lambda s, o: (16 - r if o else 0) if s == 0 else (r if o else 16)
                    k.part = f"when {'!' * ox}{sx} {'!' * oz}{sz}{when}"
                    seen_here = [s for s, o in zip(out, (ox, oz)) if o or not (ox or oz)]
                    k.box((at(x, ox), y + 0.036, at(z, oz)), (16, h, 16), ramp, i, **plain(ramp, i, seen_here + ["top", "foot"], **how))

    ring(0, 32, 14.6, white, 5, [], "", seam=True)
    ring(-0.06, 3, 15.6, rim, 3, ["top", "foot"], " !-y", lit=True)
    ring(29.06, 3, 15.6, rim, 3, ["top", "foot"], " !+y", lit=True, lid=(white, 5))
    # its level glass and valve, once on each long side: at the end of the wall, its foot at the tank's foot
    for near, a, b, side in ((0, "-z", "+x", "front"), (1, "+z", "-x", "back")):
        z = lambda d, deep: d if not near else 32 - d - deep
        x = lambda v, w: v if not near else 32 - v - w
        for y, h, when, glass in ((10, 11, "", True), (21, 11, " +y", True), (0, 10, " -y", True), (21, 2, " !+y", False), (8, 2, " !-y", False)):
            k.part = f"when !{a} !{b}{when}"
            k.box((x(13.5, 5), y, z(0.7, 1)), (5, h, 1), rim, 3, **plain(rim, 3, [side, "left", "right", *(() if glass else ("top", "foot"))]))
            if glass:
                k.box((x(15, 2), y + 0.01, z(0.2, 1)), (2, h, 1), "ember rich", 5, **plain("ember rich", 5, [side, "left", "right", "top"]))
        k.part = f"when !{a} !{b} !-y"
        k.box((x(21.2, 3), 4.6, z(0.9, 1)), (3, 3, 1), "red petal rich", 4)
    k.part = "body"


def loader(k):
    k.box((1, 0, 1), (30, 4, 30), DARK, 2, side=lambda f: f.stripes(0, 0, f.w, f.h))
    k.box((3, 4, 9), (26, 15, 20), STEEL, 2, 0.03, every=frame(STEEL, 3), back=lambda f: f.louvres(5, 4, 16, 7, DARK, 2))
    k.box((6, 19, 12), (20, 1, 14), DARK, 2, top=lambda f: (f.rect(2, 2, f.w - 4, f.h - 4, DARK, 0), f.stripes(0, 0, f.w, 1), f.stripes(0, f.h - 1, f.w, 1)))
    # two canisters in their cradle, the hose reel's post and its nozzle
    for x in (9, 17):
        k.drum((x + 3, 19.5, 19), (9, 6), "y", "alumina rich", 4, 3, side=lambda f: f.rect(0, 2, f.w, 1, "red petal rich", 3))
        k.box((x + 2, 28.4, 18), (2, 2, 2), "bronze rich", 4)
    k.box((25.6, 18, 23), (4, 13, 4), "yellow petal rich", 3, 0.05)
    k.drum((14, 11.5, 6.5), (6, 13), "z", DARK, 2, 4, front=lambda f: f.rect(1, 1, f.w - 2, f.h - 2, DARK, 3))
    k.box((12, 9.5, 2.8), (4, 4, 1), "bronze rich", 4)
    k.box((22, 6, 5), (5, 3, 5), COPPER, 3)
    k.box((23.5, 6.6, 1), (2, 2, 5), "bronze rich", 3)
    dial(k, 22, 11, 7.6)
    lamp(k, 5, 15, 8.4, "glaze green rich", 4)


def cargo(ink, up):
    """A chest on a hazard plinth with an arrow on each side and its lid: up into the ship, or down out of it."""
    def arrow(f):
        mid, foot = f.w // 2, f.h - 2
        for row in range(6):
            y = 1 + row if up else foot - row
            f.rect(mid - 1 - row, y, 2 * row + 2, 1, ink, 5)
        f.rect(mid - 2, 7 if up else 1, 4, f.h - 8, ink, 5)

    def paint(k):
        k.box((1, 0, 1), (30, 4, 30), DARK, 2, side=lambda f: f.stripes(0, 0, f.w, f.h))
        k.box((3, 4, 3), (26, 18, 26), STEEL, 2, 0.03, every=frame(STEEL, 3))
        for at, size, face in (((7, 6, 2.4), (18, 14, 1), "front"), ((7, 6, 28.6), (18, 14, 1), "back")):
            k.box(at, size, DARK, 1, **{face: arrow})
        for x in (2.4, 28.6):
            k.box((x, 6, 7), (1, 14, 18), DARK, 1, side=arrow)
        # the lid with its arrow, and a lamp at two corners
        k.box((5, 22, 5), (22, 3, 22), ink, 3, 0.05, top=lambda f: (f.rect(2, 2, f.w - 4, f.h - 4, DARK, 1), arrow(f)))
        for x, z in ((4, 4), (25, 25)):
            k.box((x, 22, z), (3, 6, 3), "bronze rich", 3)
            k.box((x + 0.5, 28, z + 0.5), (2, 2, 2), ink, 6)
    return paint


def shredder(k):
    k.box((1, 0, 1), (30, 4, 30), DARK, 2, side=lambda f: f.stripes(0, 0, f.w, f.h))
    k.box((3, 4, 3), (26, 12, 26), STEEL, 2, 0.05, every=frame(STEEL, 3), side=lambda f: f.louvres(7, 4, 12, 5, DARK, 2))
    # the hopper, open at the top: four walls, two toothed drums between them
    for at, size in (((1, 16, 1), (30, 14, 3)), ((1, 16, 28), (30, 14, 3)), ((1, 16, 4), (3, 14, 24)), ((28, 16, 4), (3, 14, 24))):
        k.box(at, size, "yellow petal rich", 3, 0.06, side=lambda f: f.stripes(0, 0, f.w, 3))
    k.box((4, 16, 4), (24, 1, 24), DARK, 0)
    lamp(k, 5, 11, 2.4, "glaze green rich", 5)
    for n, x in enumerate((10.5, 21.5)):
        k.part = f"drum {n + 1}"
        k.hinge[k.part] = (x, 22, 16)
        k.drum((x, 22, 4), (24, 7), "z", DARK, 3, 4)
        for q in range(4):
            a = math.radians(90 * q + 45 * n)
            for m in range(3):
                k.box((x + 4 * math.cos(a) - 1.5, 22 + 4 * math.sin(a) - 1.5, 5 + 8 * m + 4 * n), (3, 3, 3), "alumina rich", 4)
    k.part = "body"
    turns = ",\n  ".join(f'{{ part = "drum {n}", t = {t * 0.5}, turn = [0, 0, {way * 90 * t}] }}' for n, way in ((1, -1), (2, 1)) for t in range(5))
    k.tail = f"""
# working: its drums turn into each other while it has power by wire (the server's `ToClient::Turning`)
[[clip]]
name = "turn"
length = 2.0
loop = true
key = [
  {turns},
]

[[state]]
name = "working"
clip = "turn"
sound = "crusher.grind"
"""


def airwheel(k):
    # (its pilot looks to +z, as a cockpit's)
    wood, brass = "oak wood rich", "bronze rich"
    planked = lambda f: f.seams(6, wood, 1)
    k.box((2, 0, 2), (28, 3, 28), wood, 2, top=planked)
    # the seat: a bench with a back and a red cushion
    k.box((7, 3, 4), (18, 6, 11), wood, 3, side=planked)
    k.box((8, 9, 5), (16, 2, 10), "red petal rich", 2)
    k.box((7, 9, 2), (18, 15, 3), wood, 3, back=planked)
    k.box((9, 12, 4.4), (14, 10, 1), "red petal rich", 2)
    # the post, the drum and the wheel with its eight handles
    k.box((14, 4.9, 23.3), (4, 11, 4), wood, 2)
    k.box((11, 3, 22), (10, 2, 7), brass, 3)
    k.drum((16, 18, 21), (6, 5), "z", brass, 3, 3)
    for q in range(4):
        k.box((5, 17.2, 20 + q * 0.02), (22, 2, 2), wood, 4, turn=(0.0, 0.0, 45.0 * q) if q else None)
    for q in range(8):
        a = math.radians(45 * q + 22.5)
        k.box((16 + 8.2 * math.cos(a) - 3.5, 18.2 + 8.2 * math.sin(a) - 1, 19.9), (7, 2, 2), wood, 3, turn=(0.0, 0.0, 45.0 * q + 112.5))
    # a dial and a lantern
    k.box((23, 3, 25), (2, 15, 2), brass, 2)
    k.drum((24, 20, 24), (2, 7), "z", brass, 4, 3, back=lambda f: f.rect(1, 1, f.w - 2, f.h - 2, "straw rich", 5))


def burner(k):
    k.box((3, 0, 3), (26, 3, 26), DARK, 2)
    k.box((5, 3, 5), (22, 12, 22), "copper", 2, 0.05, side=lambda f: (f.frame("copper", 3, 2), f.rect(5, 4, 12, 6, DARK, 1), f.rect(6, 6, 10, 3, "ember rich", 4), f.rect(8, 7, 6, 2, "ember rich", 6)))
    k.box((4, 15, 4), (24, 2, 24), "bronze rich", 2, top=lambda f: (f.rect(3, 3, f.w - 6, f.h - 6, DARK, 1), f.rect(6, 6, f.w - 12, f.h - 12, "ember rich", 3)))
    # four horns round the flame, a ring over them
    for x, z in ((5, 5), (24, 5), (5, 24), (24, 24)):
        k.box((x, 17, z), (3, 9, 3), "bronze rich", 3)
    for at, size in (((4, 25, 4), (24, 2, 3)), ((4, 25, 25), (24, 2, 3)), ((4.02, 25.02, 7), (3, 2, 18)), ((25.02, 25.02, 7), (3, 2, 18))):
        k.box(at, size, "bronze rich", 4)
    k.drum((16, 16.5, 16), (4, 12), "y", "ember rich", 4, 4)
    k.drum((16, 20, 16), (5, 7), "y", "ember rich", 6, 4)


def valve(k):
    k.box((3, 0, 3), (26, 3, 26), DARK, 2)
    for x in (10, 22):
        k.drum((x, 3, 16), (18, 10), "y", "indigo rich", 3, 4, side=lambda f: f.rect(0, 5, f.w, 2, "alumina rich", 5))
        k.drum((x, 20.8, 16), (3, 4), "y", "bronze rich", 3, 3)
    k.box((7.7, 22.5, 14.8), (17, 3, 3), "copper", 3)
    k.drum((16, 24, 16), (8, 7), "y", "bronze rich", 3, 4)
    k.drum((16, 21, 12), (2, 8), "z", "red petal rich", 3, 4)


def airengine(k):
    k.box((1, 0, 1), (30, 4, 30), DARK, 2, side=lambda f: f.seams(6, DARK, 0))
    # the boiler lying down, its firebox and stack, a cylinder and a flywheel
    k.drum((5, 13, 11), (22, 15), "x", IRON, 3, 4, 0.03)
    for x in (9, 16, 23):
        k.drum((x, 13, 11), (1, 16), "x", "bronze rich", 3, 4)
    k.box((2, 4, 4), (6, 15, 14), IRON, 2, 0.04, left=lambda f: (f.rect(3, 6, 8, 6, DARK, 1), f.rect(4, 8, 6, 3, "ember rich", 5)))
    k.box((22.6, 18, 9), (4, 13, 4), IRON, 1, 0.05)
    k.box((21.6, 29, 8), (6, 3, 6), DARK, 2)
    k.box((4, 4, 21), (12, 8, 7), "bronze rich", 2)
    k.box((16, 7, 23), (9, 2, 2), STEEL, 4)
    k.drum((26, 13, 23), (3, 17), "x", "red petal rich", 2, 4)
    dial(k, 12, 20, 6)


def blades(k, at=(16, 16)):
    """The propeller's own four blades, 2.6 m across, and its brass cap."""
    x, y = at
    for q in range(4):
        a = math.radians(90 * q)
        for r, w in ((9, 6), (21, 8), (33, 7)):
            cx, cy = x + r * math.cos(a), y + r * math.sin(a)
            k.box((cx - 6, cy - w / 2, 14.4), (12, w, 2), "oak wood rich", 3 if r < 30 else 2, turn=(18.0, 0.0, 90.0 * q))
    k.drum((x, y, 12), (6, 8), "z", "bronze rich", 3, 4)


def mount(k):
    k.box((10, 0, 9), (12, 3, 16), DARK, 2)
    k.box((13, 3, 14), (6, 9, 8), IRON, 2, 0.04)
    k.drum((16, 16, 13), (13, 11), "z", IRON, 3, 4, 0.03)
    k.drum((16, 16, 25.5), (2, 8), "z", "bronze rich", 2, 4)


def propeller(k):
    mount(k)
    blades(k)


def spinning(k):
    # (lies with its axle up, as `rigid::modelled` turns it)
    for q in range(4):
        a = math.radians(90 * q)
        for r, w in ((9, 6), (21, 8), (33, 7)):
            cx, cz = 16 + r * math.cos(a), 16 + r * math.sin(a)
            k.box((cx - 6, 15, cz - w / 2), (12, 2, w), "oak wood rich", 3 if r < 30 else 2, turn=(18.0, -90.0 * q, 0.0))
    k.drum((16, 13, 16), (6, 8), "y", "bronze rich", 3, 4)


def weave(ramp, i):
    """Cloth on the outside of a bag: a clean plain weave, a lighter fold or two, a seam along two edges."""
    def draw(f):
        for y in range(32):
            for x in range(32):
                fold = math.sin((x + 0.6 * y) * math.tau / 32) + 0.5 * math.sin((2 * x - y) * math.tau / 32)
                k = i + (fold > 0.9) - ((x + y) % 2 == 0 and f.rnd.random() < 0.35) + (f.rnd.random() < 0.05)
                f.set(x, y, ramp, k)
        for q in range(32):
            f.set(q, 31, ramp, i - 2)
            f.set(31, q, ramp, i - 2)
            if q % 4 < 2:
                f.set(q, 29, ramp, i + 2)
                f.set(29, q, ramp, i + 2)
    return draw


def thruster(k):
    """Its bell to the front, its plate to the back: placed on a hull it looks at who placed it."""
    k.box((3, 3, 28), (26, 26, 4), STEEL, 2, 0.03, every=frame(STEEL, 3))
    k.box((8, 8, 17), (16, 16, 11), IRON, 3, 0.03, side=lambda f: f.seams(5, IRON, 1))
    for x, y in ((9, 25), (21, 25), (9, 5), (21, 5)):
        k.box((x, y, 19), (2, 2, 10), COPPER, 3)
    for z, long, wide in ((14, 4, 8), (10, 4, 12), (6, 4, 16), (2, 4, 19)):
        k.drum((16, 16, z), (long, wide), "z", DARK if wide > 8 else COPPER, 3, 4, front=lambda f: f.rect(1, 1, f.w - 2, f.h - 2, "ember rich", 1))
    dial(k, 12, 24, 20)


def ring(ramp, i):
    """A painted band round a drum: its slabs' sides, lit above and dark below."""
    def paint(f):
        for y in range(f.h):
            f.rect(0, y, f.w, 1, ramp, i + (y == 0) - (y == f.h - 1 and f.h > 2))
    return paint


def sleeve(k, y, long, wide=12, band=None):
    """A leg's white upper tube, its rivets, an orange ring at `band` of its height."""
    def paint(f):
        for x in range(1, f.w, 3):
            for b in (1, f.h - 2):
                f.set(x, b, WHITE, 3)
        if band is not None:
            f.rect(0, f.h - band - 2, f.w, 2, "native copper rich", 4)
            f.rect(0, f.h - band, f.w, 1, "native copper rich", 2)
    k.drum((16, y, 16), (long, wide), "y", WHITE, 6, 5, side=paint)


def rams(k, y0, y1, split, eye=True):
    """The two rams beside a leg: a dark barrel above, the bright rod it lets out below `split`, a pin at the lower end."""
    for x in (7, 25):
        if y1 > split:
            k.drum((x, split, 16), (y1 - split, 5), "y", STEEL, 2, 3, side=lambda f: f.rect(0, f.h - 2, f.w, 2, "yellow petal rich", 4))
        if split > y0:
            k.drum((x, y0, 16), (split - y0, 3), "y", "steel", 4, 2)
        if eye:
            k.drum((x, y0 + 1, 13), (6, 4), "z", STEEL, 1, 3)


def collar(k, y, wide=16):
    """A ring of dark steel round the leg, and the arms that hold its rams."""
    k.drum((16, y, 16), (3, wide), "y", STEEL, 2, 5, 0.02)
    k.box((5, y + 0.4, 14), (22, 2, 4), STEEL, 3, 0.02)


def leg(k):
    """One metre of a leg: legs stand on each other, so what runs through goes from floor to ceiling."""
    sleeve(k, 0, 32, band=15)
    for y in (2, 27):
        collar(k, y)
    rams(k, 0, 32, 12, eye=False)
    # its hose, clipped on
    k.box((15, 0, 8.6), (2, 32, 2), "coal lump rich", 2)
    for y in (9, 22):
        k.box((14, y, 8.1), (4, 2, 3), COPPER, 2)


def pad_plate(k, y, wide=42):
    """The foot's dish: a wide plate, its rim striped, a lower one on it."""
    k.drum((16, y, 16), (3, wide), "y", STEEL, 3, 8, 0.03, side=lambda f: f.stripes(0, 0, f.w, f.h) if f.w < 20 else None)
    k.drum((16, y + 3, 16), (2, wide - 12), "y", STEEL, 2, 6, 0.03)


def foot(k):
    pad_plate(k, 0)
    for t in (45.0, 135.0):
        k.box((-1, 3, 15), (34, 3, 2), STEEL, 4, turn=(0.0, t, 0.0))
    # the ankle, a spring round the bright rod, and the sleeve it goes up into
    k.drum((16, 5, 16), (4, 12), "y", STEEL, 1, 5)
    k.drum((16, 9, 16), (11, 6), "y", "steel", 4, 4)
    for y in (9.5, 12.5, 15.5):
        k.drum((16, y, 16), (2, 10), "y", "native copper rich", 4, 5, side=ring("native copper rich", 4))
    collar(k, 18)
    sleeve(k, 20, 12)
    rams(k, 6, 32, 21)
    k.box((15, 20, 8.6), (2, 12, 2), "coal lump rich", 2)


def folded_leg(k):
    """Drawn up under the hull: the dish close under a short sleeve."""
    pad_plate(k, 20, 30)
    k.drum((16, 25, 16), (2, 14), "y", STEEL, 1, 5)
    sleeve(k, 26, 6)
    rams(k, 25, 32, 25, eye=False)


def disc(sign, red=0, arc="red petal rich"):
    """A round pale face with a dark rim, ten ticks from lower left round to lower right, the first `red` of them in `arc`, and a sign under its middle."""
    def paint(f):
        c = f.w / 2
        for y in range(f.h):
            for x in range(f.w):
                r = math.hypot(x + 0.5 - c, y + 0.5 - c)
                f.px[y][x] = None
                if r < c:
                    f.set(x, y, "coal lump rich" if r > c - 1.1 else "glint rich", 1 if r > c - 1.1 else 5)
        for k in range(61):
            a = math.radians(-135 + 4.5 * k)
            for r in (c - 2.2, c - 3.1) if k < 6 * red else (c - 2.2, c - 3.2, c - 4.0) if k % 6 == 0 else ():
                f.set(int(c + math.sin(a) * r), int(c - math.cos(a) * r), arc if k < 6 * red else "coal lump rich", 3 if k < 6 * red else 1)
        for y, row in enumerate(sign):
            for x, p in enumerate(row):
                if p != ".":
                    f.set(f.w // 2 - len(row) // 2 + x, f.h - 7 + y, {"#": "coal lump rich", "b": "blue lamp", "g": "grass"}[p], 2)
    return paint


BLANK = dict.fromkeys(("back", "left", "right", "top", "foot"), lambda f: setattr(f, "px", [[None] * f.w for _ in range(f.h)]))


def wall_dial(sign, red, ring):
    """A round dial in a steel case, its back to the wall; the needle is the game's to turn (crates/client/src/models.rs `Hand`)."""
    def draw(k):
        k.drum((16, 16, 27), (5, 28), "z", ring, 3, 4)
        k.drum((16, 16, 26), (4, 25), "z", DARK, 2, 4)
        k.box((4, 4, 25.4), (24, 24, 1), "glint rich", 5, front=disc(sign, red), **BLANK)
        k.part = "needle"
        k.hinge["needle"] = (16, 16, 25)
        k.box((15.5, 14, 24.6), (1, 11, 1), "red petal rich", 3)
        k.box((14.5, 14.5, 24.2), (3, 3, 1), DARK, 2)
    return draw


def ball(k, at, r, of):
    """A round thing of drums laid on each other, `of(h)` the ramp and shade at the height `h`, -1 to 1."""
    n = 2 * round(r / 2)
    step = 2 * r / n
    for q in range(n):
        h = -1 + (2 * q + 1) / n
        wide = max(3, round(2 * r * math.sqrt(1 - h * h)))
        k.drum((at[0], at[1] + h * r - step / 2, at[2]), (round(step), wide), "y", *of(h), 3)


def horizon(k):
    k.drum((16, 0, 16), (2, 18), "y", STEEL, 2, 4)
    for x in (3.5, 26.5):
        k.box((x, 1, 14.5), (2, 14, 3), STEEL, 3)
    k.box((5.5, 1.5, 15), (21, 2, 2), STEEL, 2)
    for q in range(8):
        a = math.radians(45 * q)
        k.box((16 + math.sin(a) * 12 - 5, 14, 16 + math.cos(a) * 12 - 1), (10, 2, 2), "bronze rich", 3, turn=(0, 45 * q, 0))
    k.part = "ball"
    k.hinge["ball"] = (16, 15, 16)
    ball(k, (16, 15, 16), 9, lambda h: ("mandrill blue rich", 4) if h > 0 else ("dirt", 2))


WORLDS = {"terra": lambda h: ("limestone", 4) if abs(h) > 0.8 else ("grass", 1) if -0.2 < h < 0.5 else ("mandrill blue rich", 3), "luna": lambda h: ("regolith", 3), "mars": lambda h: ("terracotta rich", 3),
          "jupiter": lambda h: ("sandstone", 3) if int(h * 6 + 9) % 2 else ("terracotta rich", 4), "callisto": lambda h: ("shale", 1), "venus": lambda h: ("yellow petal rich", 4), "mercury": lambda h: ("granite", 1), "station": lambda h: (STEEL, 4),
          "io": lambda h: ("yellow petal rich", 2) if abs(h) < 0.6 else ("ochre", 1), "titan": lambda h: ("ochre", 3), "saturn": lambda h: ("sandstone", 4) if int(h * 6 + 9) % 2 else ("sandstone", 3),
          "uranus": lambda h: ("verdigris rich", 4), "neptune": lambda h: ("mandrill blue rich", 2), "pluto": lambda h: ("red tholin", 2) if -0.4 < h < 0 else ("limestone", 3),
          # (the other moons share two: at this size they look alike; `LIKE` in crates/client/src/dials.rs says which)
          "ice moon": lambda h: ("ice", 4), "small rock": lambda h: ("moonlet dust", 1)}


def nav_table(k):
    for x in (3, 25):
        for z in (3, 25):
            k.box((x, 0, z), (4, 12, 4), DARK, 2)
    k.box((1, 12, 1), (30, 4, 30), STEEL, 2, 0.03, side=frame(STEEL, 2, 1))
    grid = lambda f: [f.rect(x, y, 1, 1, "blue lamp", 3 if x % 5 == 0 or y % 5 == 0 else 0) for x in range(f.w) for y in range(f.h)]
    k.box((3, 15.4, 3), (26, 1, 26), "blue lamp", 0, top=grid)
    for name, of in WORLDS.items():
        k.part = f"globe {name}"
        k.hinge[k.part] = (16, 24, 16)
        ball(k, (16, 24, 16), 6, of)
        if name == "saturn":
            k.drum((16, 23.5, 16), (1, 18), "y", "sandstone", 2, 3)


def lump(ramp, i):
    """A few broken lumps, for a thing dug up."""
    def draw(k):
        k.item = 0.4
        for x, y, z, w, h in ((7, 0, 9, 10, 8), (16.5, 0, 12, 9, 6), (11, 0, 19, 7, 5), (12.5, 6.5, 12.5, 7, 6)):
            k.box((x, y, z), (w, h, w), ramp, i, turn=[0.0, (23.0 * x) % 80, 0.0], every=lambda f: (f.rect(0, 0, f.w, 1, ramp, i + 1), f.set(f.w // 2, f.h // 2, ramp, i + 2)))
    return draw


def flask(ramp, i):
    """A glass flask of a liquid in steel hoops, a valve on top."""
    def draw(k):
        k.item = 0.4
        k.drum((16, 0, 16), (3, 13), "y", STEEL, 3)
        k.drum((16, 2.8, 16.02), (13, 11), "y", ramp, i, 4, side=lambda f: f.rect(1, 1, 1, f.h - 2, "glint rich", 6))
        k.drum((16, 8, 16), (2, 13), "y", STEEL, 5)
        k.drum((16, 15.6, 16), (3, 12), "y", STEEL, 3)
        k.box((14.5, 18.4, 14.5), (3, 4, 3), "bronze rich", 4)
        k.box((12.5, 22, 15), (7, 1, 2), "red petal rich", 4)
    return draw


def mast(k):
    """The flux mast: a lattice foot, a tall coil of tape, a ball of iridium at its tip."""
    k.box((2, 0, 2), (28, 4, 28), DARK, 2, 0.02, side=lambda f: f.stripes(0, 0, f.w, 2))
    for x, z in ((4, 4), (25, 4), (4, 25), (25, 25)):
        k.box((x, 3.8, z), (3, 12, 3), STEEL, 3)
        k.box((x - 0.5, 15.5, z - 0.5), (4, 2, 4), "bakelite rich", 3)
    k.box((4.5, 12, 4.5), (23, 3, 23), STEEL, 4, side=lambda f: f.seams(5, STEEL, 1))
    k.box((9, 3.9, 9), (14, 9, 14), IRON, 3, 0.02, front=lambda f: (f.rect(3, 2, 8, 3, "indigo rich", 6), f.rect(3, 6, 2, 1, "glaze green rich", 6)))
    y = 14.8
    for q in range(7):
        k.drum((16, y, 16), (7, 11 - q), "y", COPPER if q % 2 else "indigo rich", 3, 4, side=lambda f: [f.rect(0, r, f.w, 1, DARK, 2) for r in range(1, f.h, 2)])
        k.drum((16, y + 6.8, 16), (2, 14 - q), "y", "alumina rich", 5, 4)
        y += 8.6
    k.drum((16, y, 16), (22, 3), "y", STEEL, 5, 3)
    k.box((11.5, y + 20, 11.5), (9, 9, 9), "glint rich", 4)
    k.box((13, y + 18.5, 13), (6, 12, 6), "glint rich", 6)


def iceborer(k):
    """The ice borer: a derrick leaning over its hole, a hot crown at the end of its string, a drum of cable behind."""
    k.away = True
    k.box((3, 0, 6), (26, 4, 26), DARK, 2, 0.02, side=lambda f: f.stripes(2, 1, f.w - 4, 2))
    k.box((5, 3.8, 18), (22, 13, 12), "alumina rich", 5, 0.01, side=lambda f: f.louvres(3, 3, max(1, f.w - 6), 6, DARK, 2), back=lambda f: (f.rect(3, 3, 7, 4, "indigo rich", 6), f.rect(13, 3, 2, 2, "red petal rich", 4), f.rect(17, 3, 2, 2, "glaze green rich", 6)))
    k.drum((16, 21, 23), (18, 10), "x", IRON, 3, 4, side=lambda f: [f.rect(q, 0, 1, f.h, COPPER, 3) for q in range(0, f.w, 2)])
    for x in (5, 24):
        k.box((x, 3.7, 9), (3, 36, 3), "acid rich", 4, 0.02, turn=[-18.0, 0.0, 0.0])
        k.box((x - 0.03 if x == 5 else x + 0.03, 15.97, 20.03), (3, 7, 5), STEEL, 3)
    k.box((5, 35.5, -3.5), (22, 4, 5), "acid rich", 3, 0.02)
    k.drum((14.5, 34, -1), (3, 8), "x", STEEL, 4, 4)
    k.drum((16, 12, -8), (22, 5), "y", STEEL, 4, 3)
    k.drum((16, 6, -8), (7, 14), "y", IRON, 3, 5)
    k.drum((16, 3, -8.02), (4, 16), "y", "ember rich", 4, 5)
    for q in range(6):
        a = math.radians(60 * q)
        k.box((16 + 6 * math.cos(a) - 1, 1, -8 + 6 * math.sin(a) - 1), (2, 3, 2), "indigo rich", 7)


def column(k):
    """The isotope column: a steel tower of plates in hoops, pipes up one side, a violet glass at its foot, a panel."""
    k.box((2, 0, 2), (28, 5, 28), DARK, 2, 0.02)
    k.drum((16, 4.8, 17), (46, 18), "y", STEEL, 4, 5, 0.01, side=lambda f: [f.rect(0, r, f.w, 1, STEEL, 2) for r in range(4, f.h, 6)])
    for y in (8, 22, 36, 48):
        k.drum((16, y, 17.02), (3, 20), "y", IRON, 3, 5)
    k.drum((16, 50.7, 17), (4, 12), "y", STEEL, 5, 4)
    for x in (5.5, 24):
        k.drum((x + 1.5, 4.5, 26.5), (44, 3), "y", COPPER, 3, 3)
        k.box((x + 0.03, 47.5, 20), (3, 3, 8), COPPER, 3)
    k.box((8, 4.7, 2.8), (16, 15, 7), "alumina rich", 5, 0.01, front=lambda f: (f.frame("alumina rich", 3, 1, False), f.rect(3, 3, 6, 8, "heavy ice", 3), f.rect(4, 4, 1, 6, "heavy ice", 4), f.rect(11, 3, 2, 2, "glaze green rich", 6), f.rect(11, 7, 2, 2, "red petal rich", 3)))


def rover(k):
    """Three metres of buggy, its middle over the block's: white panels on a dark frame, a panel for a roof, a rack behind; it looks to +z.
    The wheels ("wheel ...", ahead and to its left +z +x) and the steering wheel are parts the client turns (crates/client/src/rovers.rs)."""
    k.item = 0.08
    white, mark, frame_ = "alumina rich", "ember rich", IRON
    # the tray and its two long rails, a bumper at each end
    k.box((5, 11, -26), (22, 3, 84), DARK, 2, 0.02)
    for x in (2.5, 26.5):
        k.box((x, 9.4, -30), (3, 4, 92), frame_, 3, 0.03)
    k.box((-3, 9.2, 60.2), (38, 5, 3), frame_, 4, 0.03, front=lambda f: f.stripes(0, 1, 7, 3), back=lambda f: (f.stripes(0, 1, 7, 3), f.stripes(f.w - 7, 1, 7, 3)))
    k.box((-3, 9.2, -33.2), (38, 5, 3), frame_, 4, 0.03, front=lambda f: (f.stripes(0, 1, 7, 3), f.stripes(f.w - 7, 1, 7, 3)))
    # the nose: a sloping deck with an orange stripe, a grille, two lamps in their rims
    k.box((3, 14, 38), (26, 9, 21), white, 4, 0.01, top=lambda f: (f.frame(white, 4, 1), f.rect(4, 0, 4, f.h, mark, 4)), back=lambda f: (f.louvres(8, 2, 10, 5, DARK, 2),), side=lambda f: f.rect(0, f.h - 2, f.w, 1, frame_, 2))
    k.box((4.4, 21.4, 36.6), (23, 4, 12), white, 3, turn=[24.0, 0.0, 0.0], top=lambda f: f.rect(3, 0, 4, f.h, mark, 4))
    for x in (4.2, 22.2):
        k.drum((x + 2.8, 18.6, 58.2), (3, 7), "z", DARK, 3, 4)
    # two seats, red cushions on aluminium
    for x in (-2.6, 18.6):
        k.box((x, 14, 1), (15, 5, 15), STEEL, 3, 0.02)
        k.box((x + 1, 18.4, 2.1), (13, 3, 14), "red petal rich", 2, top=lambda f: f.seams(4, "red petal rich", 1))
        k.box((x + 1, 20.6, -1.2), (13, 17, 3), "red petal rich", 2, turn=[-9.0, 0.0, 0.0], back=lambda f: f.seams(4, "red petal rich", 1), front=lambda f: f.metal(STEEL, 3, 0.02))
    # the battery between them, its green lamp, and the dashboard over the nose
    k.box((13, 13.9, -4), (6, 9, 22), "yellow petal rich", 2, 0.02, top=lambda f: (f.rect(1, 2, 4, 5, DARK, 2), f.rect(2, 12, 2, 2, "glaze green rich", 7)))
    k.box((0, 23, 33.4), (32, 5, 5), DARK, 3, front=lambda f: (f.rect(6, 1, 6, 3, "glaze green rich", 5), f.rect(14, 1, 2, 2, mark, 5), f.rect(18, 1, 9, 3, "indigo rich", 4)))
    k.box((22.6, 20.4, 26.4), (2, 2, 10), frame_, 2, turn=[28.0, 0.0, 0.0])
    # the cage and the panel it carries
    for x in (-3.6, 33.6):
        k.box((x, 13, -8), (2, 48, 2), white, 5)
        k.box((x, 22, 33), (2, 40, 2), white, 5, turn=[-9.0, 0.0, 0.0])
        k.box((x - 0.05, 59.05, -8.4), (2, 2, 40), white, 5)
        k.box((x + 0.05, 12.95, -7.95), (2, 2, 46), frame_, 3)
    for z in (-7.4, 28.6):
        k.box((-3, 59.2, z), (38, 2, 2), white, 4)

    def cells(f):
        f.metal("indigo rich", 2)
        for x in range(0, f.w, 7):
            f.rect(x, 0, 1, f.h, STEEL, 5)
        for y in range(0, f.h, 7):
            f.rect(0, y, f.w, 1, STEEL, 4)
        f.frame(STEEL, 5, 1, False)
    k.box((-6.4, 61.2, -12.5), (45, 2, 48), STEEL, 4, top=cells, foot=lambda f: f.metal(white, 3))
    # the rack: a crate in a low rail, two straps and two latches
    k.box((3, 14, -28), (26, 5, 18), DARK, 2, 0.02)
    k.box((1.6, 19, -30.2), (29, 15, 20), white, 4, 0.02, side=lambda f: (f.frame(frame_, 3, 1), f.rect(6, 0, 3, f.h, mark, 3), f.rect(f.w - 9, 0, 3, f.h, mark, 3)), top=lambda f: (f.frame(frame_, 3, 1), f.rect(6, 0, 3, f.h, mark, 3), f.rect(f.w - 9, 0, 3, f.h, mark, 3)), front=lambda f: (f.rect(0, 4, f.w, 1, DARK, 1), f.rect(12, 3, 5, 4, "bronze rich", 4)))
    # a guard over each wheel, a whip aerial and a small dish
    for x in (-13.4, 35.4):
        for z in (-16, 48):
            k.box((x, 30.2, z - 10.1), (10, 1, 20), white, 4, 0.02)
            for d, a in ((-16.4, 32.0), (9.0, -32.0)):
                k.box((x + 0.02, 27.2, z + d), (10, 1, 8), white, 3, 0.02, turn=[-a, 0.0, 0.0])
            k.box((3.0 if x < 0 else 26.0, 27, z - 1), (3, 3, 3), frame_, 3)
            k.box((-4 if x < 0 else 28, 28.6, z - 0.9), (8, 2, 2), frame_, 3)
    k.box((-1.4, 62, -10), (1, 26, 1), DARK, 4)
    k.box((-2.4, 87.6, -11), (3, 2, 3), "red petal rich", 4)
    k.box((29, 62.8, 30), (2, 6, 2), DARK, 3)
    k.drum((30, 69.4, 31.4), (2, 10), "z", "bronze rich", 5, 4)
    k.box((29.5, 68.9, 33.2), (1, 1, 4), STEEL, 4)
    # its lamps, lit (the client hides them while they are off)
    k.part = "glow"
    for x in (5, 23):
        k.box((x, 16.6, 60.9), (4, 4, 1), "lamp", 4)
    for x in (-1, 29):
        k.box((x, 15, -31), (4, 3, 1), "red petal rich", 6)
    k.part = "steer"
    k.hinge["steer"] = (23.6, 26.4, 25.4)
    for q in range(6):
        a = math.radians(60 * q)
        k.box((23.6 + 4.2 * math.cos(a) - 0.75, 26.4 + 4.2 * math.sin(a) - 2.5, 24.6), (1, 5, 1), DARK, 2, turn=[0.0, 0.0, 60.0 * q])
    k.box((19.6, 25.9, 24.7), (8, 1, 1), DARK, 3)
    # the wheels: a woven tyre with ribs round an open hub
    for n, x, z in (("fl", 41.5, 48), ("fr", -9.5, 48), ("bl", 41.5, -16), ("br", -9.5, -16)):
        k.part = f"wheel {n}"
        k.hinge[k.part] = (x, 13.4, z)
        k.drum((x - 4, 13.4, z), (8, 26), "x", DARK, 2, 8, 0.0, every=lambda f: [f.rect(0, y, f.w, 1, STEEL, 2) for y in range(1, f.h, 3)] if f.w > 6 and f.h < 10 else None)
        out = x + (3.6 if x > 16 else -4.6)
        k.drum((out, 13.4, z), (1, 17), "x", STEEL, 4, 5)
        k.drum((out + (0.6 if x > 16 else -0.6), 13.4, z), (1, 7), "x", mark, 4, 4)
        for a in (0, 60, 120):
            k.box((out + (0.35 if x > 16 else -0.35), 12.4, z - 8), (1, 2, 16), DARK, 3, turn=[float(a), 0.0, 0.0])


def hot_vent(k):
    """A black smoker, two metres of chimney on a skirt of old sulfide, its mouths lit from inside."""
    rock, salt = "vent sulfide", "alumina rich"
    def crust(f):
        for _ in range(f.w * f.h // 26 + 1):
            f.rect(k.rnd.randrange(f.w), k.rnd.randrange(f.h), 2, 1, k.rnd.choice((salt, "yellow petal rich", "bronze rich")), k.rnd.choice((2, 3, 4)))
    k.drum((16, 2, 16), (5, 30), "y", rock, 1, 4, every=crust)
    k.drum((15.5, 9, 16.5), (11, 22), "y", rock, 1, 4, every=crust)
    k.drum((16, 22, 16), (18, 15), "y", rock, 2, 4, every=crust)
    k.drum((15, 40, 15.4), (20, 10), "y", rock, 2, 4, every=crust)
    k.drum((15.6, 53, 15), (8, 12), "y", rock, 1, 3, every=crust)
    k.drum((15.6, 56.6, 15), (2, 7), "y", "ember rich", 6, 3)
    k.box((22, 6, 9), (6, 22, 6), rock, 2, turn=[0.0, 20.0, -9.0], every=crust)
    k.box((24.6, 27.4, 10.4), (3, 2, 3), "ember rich", 6)
    k.box((4, 5, 19), (5, 15, 5), rock, 1, turn=[0.0, 40.0, 11.0], every=crust)
    k.box((4.2, 19.4, 20), (3, 2, 3), "ember rich", 5)
    for q, h in ((0, 12), (1, 24), (2, 33), (3, 44)):
        a = 1.7 * q
        k.box((16 + 5.6 * math.cos(a) - 1, h, 16 + 5.6 * math.sin(a) - 1), (2, 6, 2), "ember rich", 4, turn=[0.0, 0.0, 14.0 * (q % 2 * 2 - 1)])


def small_vent(k):
    """Three knee-high chimneys, white with salts at the lips."""
    for x, z, h, w in ((12, 14, 17, 8), (21, 19, 11, 7), (14, 23, 7, 6)):
        k.drum((x, h / 2, z), (h, w), "y", "vent sulfide", 2, 3)
        k.drum((x, h, z), (2, w + 1), "y", "alumina rich", 3, 3)
        k.drum((x, h + 0.7, z), (2, w - 3), "y", "ember rich", 5, 2)


def tube_worms(k):
    """White tubes in a clump, a red plume out of each."""
    for n in range(11):
        a, r = n * 2.4, 2.6 * math.sqrt(n)
        x, z, h = 16 + r * math.cos(a), 16 + r * math.sin(a), round(24 - 1.4 * n) + k.rnd.randrange(5)
        lean = [7.0 * math.sin(a), 0.0, -7.0 * math.cos(a)]
        k.box((x - 1, 0, z - 1), (2, h, 2), "alumina rich", 4 - n % 2, turn=lean, side=lambda f: f.louvres(0, 0, f.w, f.h, "alumina rich", 4, 4))
        k.box((x - 1.5 + 0.13 * h * math.cos(a) * 0.5, h - 1, z - 1.5 + 0.13 * h * math.sin(a) * 0.5), (3, 5, 3), "red petal rich", 4, turn=lean, side=lambda f: f.rect(1, 0, 1, f.h, "red petal rich", 6))


def glow_mat(k):
    """A low mat of living glass, its fringe up."""
    for n in range(7):
        a, r = n * 2.4, 3.3 * math.sqrt(n)
        x, z, w = 16 + r * math.cos(a), 16 + r * math.sin(a), 9 - n // 2
        k.drum((x, 1.0 + 0.3 * (n % 3), z), (2, w), "y", "glaze green rich", 4 + n % 2, 3, top=lambda f: f.rect(f.w // 2 - 1, f.h // 2 - 1, 2, 2, "glaze green rich", 7))
        if n % 2:
            k.box((x - 0.5, 1.5, z - 0.5), (1, 5 + n, 1), "glaze green rich", 7, turn=[10.0 * math.sin(a), 0.0, -10.0 * math.cos(a)])


def sea_lantern(k):
    """Stalks with a lamp of violet light on each, as deep as nothing has eyes for."""
    for x, z, h, w in ((16, 16, 20, 7), (9, 20, 12, 5), (22, 11, 14, 5), (21, 23, 8, 4)):
        k.box((x - 0.5, 0, z - 0.5), (1, h, 1), "indigo rich", 5)
        k.drum((x, h + w / 2 - 1, z), (w, w), "y", "heavy ice", 5, 3)
        k.box((x - 1, h, z - 1), (2, w - 1, 2), "red petal rich", 7)
        for q in range(4):
            t = 1.57 * q + 0.4
            k.box((x + w * 0.45 * math.cos(t) - 0.5, h - 5, z + w * 0.45 * math.sin(t) - 0.5), (1, 5, 1), "indigo rich", 6)


def pearl_shell(great):
    def draw(k):
        """An open shell, mother-of-pearl inside."""
        s = 1.7 if great else 1.0
        w, d = round(16 * s), round(13 * s)
        pearl = lambda f: (f.rect(1, 1, f.w - 2, f.h - 2, "glint rich", 6), [f.rect(2 + q * 3, 1, 1, f.h - 2, ("heavy ice", "red petal rich", "glaze green rich")[q % 3], 6) for q in range((f.w - 3) // 3)], f.frame("bronze rich", 3, 1, False))
        ribs = lambda f: [f.rect(q, 0, 1, f.h, DARK, 3) for q in range(1, f.w, 3)]
        x, z = 16 - w / 2, 16 - d / 2
        k.box((x, 0, z), (w, 3, d), "serpentinite" if "serpentinite" in RAMPS else DARK, 3, every=ribs, top=pearl)
        k.box((x + 0.05, 0.6 + 0.44 * d, z - 0.27 * d), (w, 3, d), "serpentinite" if "serpentinite" in RAMPS else DARK, 3, turn=[-62.0, 0.0, 0.0], every=ribs, foot=pearl)
        for q in range(3 if great else 1):
            r = 3 if great else 4
            k.drum((16 + (q - 1) * 6 if great else 16, 4.2, 17 + q % 2 * 3), (r, r), "y", "glint rich", 7, 3)
    return draw


def lantern_jelly(k):
    """A bell of light with its strings down, facing +z (it swims bell first, along +y)."""
    k.part = "glow"
    k.drum((16, 20, 16), (4, 13), "y", "heavy ice", 1, 4)
    k.drum((16, 23.4, 16), (3, 9), "y", "heavy ice", 2, 4)
    k.drum((16, 17.6, 16), (2, 14), "y", "indigo rich", 6, 4)
    k.box((14.5, 15, 14.5), (3, 6, 3), "red petal rich", 7)
    for q in range(6):
        a = q * 1.05
        k.box((15.5 + 5.6 * math.cos(a), 7 + q % 2 * 3, 15.5 + 5.6 * math.sin(a)), (1, 11 - q % 2 * 3, 1), "indigo rich", 5, turn=[6.0 * math.sin(a), 0.0, -6.0 * math.cos(a)])


def glass_fish(k):
    """A hand long, clear as glass but for the line of light on its flank; its nose to +z."""
    k.box((15, 14.5, 11), (2, 3, 10), "indigo rich", 2)
    k.box((15.5, 13.5, 6.5), (1, 5, 4), "indigo rich", 2)
    k.part = "glow"
    k.box((14.6, 15.5, 12), (1, 1, 7), "glaze green rich", 7)
    k.box((16.4, 15.5, 12), (1, 1, 7), "glaze green rich", 7)
    k.box((15.5, 17.2, 19), (1, 1, 2), "yellow petal rich", 6)


def comb_jelly(k):
    """An oval of eight rows of colour, its mouth to +z."""
    k.part = "glow"
    for q, ramp in enumerate(("red petal rich", "yellow petal rich", "glaze green rich", "heavy ice")):
        a = math.pi * q / 4
        for s in (1, -1):
            x, y = 16 + 4.4 * s * math.cos(a), 16 + 4.4 * s * math.sin(a)
            k.box((x - 0.5, y - 0.5, 9.5), (1, 1, 13), ramp, 6)
    for z in (8, 22):
        k.drum((16, 16, z + 1), (2, 6), "z", "heavy ice", 5, 3)


def nacre(k):
    """Three thin shards of mother-of-pearl."""
    k.item = 0.4
    shine = lambda f: [f.rect(k.rnd.randrange(max(1, f.w - 3)), k.rnd.randrange(f.h), 4, 1, c, 6) for c in ("heavy ice", "red petal rich", "glaze green rich", "glint rich")]
    for q, (x, z, w, d) in enumerate(((8, 9, 13, 10), (13.4, 13.2, 11, 9), (7.4, 17, 9, 7))):
        k.box((x, 0.4 + 2.1 * q, z), (w, 2, d), "glint rich", 5, turn=[4.0 * q - 3.0, 31.0 * q, 5.0 - 5.0 * q], every=shine)


def black_ice(k):
    """Three black shards, each with an edge that still glows."""
    for x, z, h, a in ((9, 14, 17, -14), (17, 17, 23, 8), (22, 11, 13, 21)):
        k.box((x - 3, 0, z - 3), (7, h, 6), "coal lump rich", 2, 0.3, turn=[0.0, float(a * 2), float(a)], side=lambda f: (f.frame("coal lump rich", 4, 1), f.rect(1, 1, 1, f.h - 2, "ember rich", 6)), front=lambda f: (f.frame("coal lump rich", 4, 1), f.rect(f.w - 2, 1, 1, f.h - 2, "ember rich", 6)))


def nacre_plate(k):
    """A plate of titanium under a sheet of nacre."""
    k.item = 0.4
    k.box((5, 0, 7), (22, 3, 18), STEEL, 5)
    shine = lambda f: [f.rect((q * 5 + y // 2) % f.w, y, 3, 1, c, 6) for q, c in enumerate(("heavy ice", "red petal rich", "glaze green rich", "heavy ice")) for y in range(f.h)]
    k.box((6, 2.9, 8), (20, 2, 16), "glint rich", 5, top=lambda f: (shine(f), f.frame("glint rich", 6, 1, False)))


def deep_one(what):
    """A length of the thing under the ice, black, its nose to +z: the head with its two small eyes, the body with a lamp low on each flank, the tail."""
    black = "coal lump rich"

    def draw(k):
        if what == "head":
            k.box((2, 6, -4), (28, 20, 24), black, 0)
            k.box((5, 8, 19), (22, 14, 14), black, 0)
            k.box((7, 4, 14), (18, 5, 22), black, 1, turn=[6.0, 0.0, 0.0])
            for x in (3, 26):
                k.box((x, 19, -10), (3, 9, 18), black, 0, turn=[-68.0, 0.0, 0.0])
            k.part = "glow"
            for x in (4.2, 26.8):
                k.box((x, 18, 24), (1, 1, 1), "red petal rich", 5)
        elif what == "body":
            k.box((3, 5, -3), (26, 22, 38), black, 0)
            k.box((0.5, 9, 0), (31, 13, 32), black, 0)
            k.box((14, 26, 6), (4, 9, 18), black, 0, turn=[-14.0, 0.0, 0.0])
            for x, a in ((-9, 28.0), (29, -28.0)):
                k.box((x, 7, 8), (12, 2, 15), black, 0, turn=[0.0, 0.0, a])
            k.part = "glow"
            for x in (0, 31):
                k.box((x, 13, 15), (1, 2, 2), "heavy ice", 5)
        else:
            k.box((9, 9, 2), (14, 14, 32), black, 0)
            k.box((13, 11, -26), (6, 10, 30), black, 0)
            k.box((14.5, 0, -40), (3, 32, 20), black, 0)
            k.part = "glow"
            k.box((15.5, 15.5, -41), (1, 1, 1), "heavy ice", 5)
    return draw


def vent_turbine(k):
    """A squat dome of titanium on four clawed feet, a throat below that draws the hot water in and a wheel of blades behind bars."""
    white = "alumina rich"
    for x in (1, 25):
        for z in (1, 25):
            k.box((x, 0, z), (6, 7, 6), DARK, 3, 0.02)
    k.drum((16, 5, 16), (4, 24), "y", "bronze rich", 3, 5)
    k.drum((16, 13, 16), (13, 30), "y", white, 4, 5, 0.01, side=lambda f: f.louvres(1, 3, f.w - 2, 7, DARK, 2))
    k.drum((16, 21, 16), (4, 32), "y", STEEL, 5, 5)
    k.drum((16, 25, 16), (5, 22), "y", white, 5, 5, 0.01)
    k.drum((16, 28.6, 16), (3, 12), "y", "ember rich", 4, 4)
    for a in range(0, 180, 45):
        k.box((3, 10, 15), (26, 6, 2), "bronze rich", 4, turn=[0.0, a + 9.0, 0.0])
    k.box((11, 4, -0.4), (10, 12, 5), STEEL, 4, 0.01, front=lambda f: (f.rect(2, 2, 6, 5, "glaze green rich", 5), f.rect(3, 9, 2, 1, "yellow petal rich", 6)))


def diver(white, wi, mark, mi, rib, ri):
    """A stubby diving craft, a ball of 2.3 m across: a tub and a round back in `white`, ribs of `rib` for a bubble over two seats, a fan in a ring
    on each side, a crate behind; it looks to +z. Its lamps are the part "glow", which the client hides while they are off."""
    def draw(k):
        k.item = 0.09
        # the tub: a round floor over two skids, a belt in the mark's colour round it
        for x in (-8, 36):
            k.box((x, 0, -18), (4, 3, 68), IRON, 3, 0.03)
            for z in (-8, 34):
                k.box((x + 0.6, 2.6, z), (3, 7, 4), DARK, 3)
        k.drum((16, 9, 16), (8, 52), "y", white, wi - 1, 5, 0.01)
        k.drum((16, 16, 16), (9, 66), "y", white, wi, 6, 0.01)
        k.drum((16, 21.2, 16), (3, 70), "y", mark, mi, 6)
        # the round back: tanks and the battery behind the seats
        k.box((-6, 22, -17), (44, 34, 17), white, wi, 0.01, top=lambda f: f.frame(white, wi, 1), front=lambda f: (f.rect(20, 0, 4, f.h, mark, mi), f.louvres(5, 8, 11, 9, DARK, 2), f.louvres(28, 8, 11, 9, DARK, 2)))
        k.box((-12, 24, -10), (56, 26, 13), white, wi, 0.01, side=lambda f: f.frame(white, wi, 1))
        k.box((1, 55, -13), (30, 8, 13), white, wi, 0.01, top=lambda f: f.rect(13, 0, 4, f.h, mark, mi))
        for x in (0.5, 25.5):
            k.drum((x + 3, 40, -16), (30, 10), "y", STEEL, 5, 4)
        # the crate over the tail
        k.box((3, 25, -31), (26, 19, 13), DARK, 3, 0.02, side=lambda f: (f.frame(IRON, 4, 1), f.rect(f.w // 2 - 2, 0, 3, f.h, mark, mi)), front=lambda f: (f.frame(IRON, 4, 1), f.rect(6, 0, 3, f.h, mark, mi), f.rect(17, 0, 3, f.h, mark, mi)), top=lambda f: f.frame(IRON, 4, 1))
        # two seats and what stands before them: a slab of dials with a green sounder
        for x in (-2.6, 18.6):
            k.box((x + 1, 25, 6), (13, 3, 14), "indigo rich", 2, top=lambda f: f.seams(4, "indigo rich", 1))
            k.box((x + 1, 27.6, 3.2), (13, 17, 3), "indigo rich", 2, turn=[-9.0, 0.0, 0.0], back=lambda f: f.seams(4, "indigo rich", 1))
        k.box((0, 25, 35), (32, 7, 5), DARK, 3, front=lambda f: (f.rect(2, 1, 8, 5, "glaze green rich", 5), f.rect(4, 2, 2, 2, "glaze green rich", 7), f.rect(13, 2, 6, 1, "bronze rich", 5), f.rect(22, 1, 8, 5, "indigo rich", 5)))
        # the bubble: five ribs up from the belt, leaning in to the ring on top, and a hoop half way up
        lean = math.degrees(math.atan2(19, 21))
        for a in (-72, -36, 0, 36, 72):
            t = math.radians(a)
            k.box((15 + 33 * math.sin(t), 23, 15 + 33 * math.cos(t)), (2, 23, 2), rib, ri, turn=[0.0, float(a), 0.0])
            k.box((15 + 23.5 * math.sin(t), 41, 13 + 24.5 * math.cos(t)), (2, 28, 2), rib, ri, turn=[-lean, float(a), 0.0])
        for a in range(-72, 73, 24):
            t = math.radians(a)
            k.box((16 + 33.4 * math.sin(t) - 7, 44.4, 16 + 33.4 * math.cos(t) - 1), (14, 2, 2), rib, ri, turn=[0.0, float(a), 0.0])
        k.drum((16, 65, 10), (4, 30), "y", white, wi, 5, 0.01)
        k.drum((16, 67.6, 10), (3, 17), "y", rib, ri, 4)
        k.box((9, 69, 9), (14, 2, 2), DARK, 4)
        # a fan in a ring on each side
        for x in (-20.5, 45.5):
            k.drum((x + 3.5, 34, -8), (9, 15), "z", rib, ri - 1, 5)
            k.drum((x + 3.5, 34, -8), (10, 11), "z", DARK, 1, 4)
            for a in (0, 60, 120):
                k.box((x + 2.5, 28.6, -14), (2, 11, 1), "bronze rich", 4, turn=[0.0, 0.0, float(a)])
        # two arms for its claws, folded under the nose
        for x in (4, 25):
            k.box((x, 12, 48), (3, 3, 7), STEEL, 4)
            k.box((x + 0.4, 9.4, 52.6), (2, 5, 2), STEEL, 5)
        k.part = "glow"
        for x in (-6, 31):
            k.box((x, 15.4, 45.4), (7, 5, 2), "lamp", 4)
        k.box((13, 61.6, 26.4), (6, 3, 2), "lamp", 4)
        for x in (-7, 36):
            k.box((x, 48, -18.2), (3, 3, 1), "red petal rich", 6)
    return draw


def boat(k):
    """Nearly five metres of open boat, its middle over the block's: a white aluminium hull with an orange stripe, two seats behind a low
    screen, a crate at the stern and an electric motor behind it; it looks to +z. The deck lies over the waterline, so no sea stands in it."""
    k.item = 0.07
    white, mark = "alumina rich", "ember rich"
    # the keel, the bottom and the sides, narrowing to the bow
    k.box((13, 0, -56), (6, 4, 110), DARK, 3, 0.02)
    k.box((3, 3, -58), (26, 6, 96), IRON, 4, 0.02)
    k.box((6, 4, 38), (20, 6, 18), IRON, 4, 0.02)
    k.box((10, 6, 56), (12, 6, 14), IRON, 4, 0.02)
    def side(f):
        f.metal(white, 5, 0.01)
        f.rect(0, 2, f.w, 3, mark, 5)
        f.rect(0, f.h - 1, f.w, 1, DARK, 3)
    for x in (-3, 31):
        k.box((x, 8, -60), (4, 14, 98), white, 5, 0.01, side=side)
        k.box((x - 0.4, 21.6, -60.4), (5, 2, 99), DARK, 3)
    for s in (-1, 1):
        k.box((16 + s * 12.6 - 2, 8, 36), (4, 14, 26), white, 5, 0.01, turn=[0.0, -21.0 * s, 0.0], side=side)
        k.box((16 + s * 6.0 - 2, 9, 57), (4, 13, 17), white, 5, 0.01, turn=[0.0, -33.0 * s, 0.0], side=side)
    k.box((13.4, 9, 69.4), (5, 14, 4), white, 5, front=lambda f: f.rect(0, 2, f.w, 3, mark, 5))
    k.box((-2, 9, -62), (36, 12, 4), white, 4, back=lambda f: (f.rect(0, 2, f.w, 3, mark, 5), f.louvres(12, 7, 14, 5, DARK, 2)))
    # the deck, a grating over the bilge, and the foredeck with its hatch and a cleat
    k.box((1, 14, -58), (30, 2, 96), STEEL, 3, top=lambda f: f.seams(6, STEEL, 2))
    k.box((4, 19, 34), (24, 3, 24), white, 4, 0.01, top=lambda f: (f.frame(DARK, 3, 1), f.rect(8, 6, 8, 8, DARK, 2)))
    k.box((9, 19.4, 56), (14, 3, 12), white, 4, 0.01)
    k.box((14, 22.2, 60), (4, 2, 4), "bronze rich", 4)
    # the console, its screen and its green dials
    k.box((5, 16, 22), (22, 14, 8), DARK, 3, front=lambda f: (f.rect(3, 3, 6, 4, "glaze green rich", 5), f.rect(11, 3, 3, 3, mark, 5), f.rect(16, 3, 4, 4, "indigo rich", 4)))
    k.box((4, 29, 27.4), (24, 11, 1), "indigo rich", 6, turn=[-24.0, 0.0, 0.0], every=lambda f: f.frame(STEEL, 5, 1, False))
    # two seats, one behind the other, red cushions on aluminium
    for z in (-13, -40):
        k.box((8, 16, z), (16, 4, 16), STEEL, 3, 0.02)
        k.box((9, 19.4, z + 1), (14, 3, 14), "red petal rich", 2, top=lambda f: f.seams(4, "red petal rich", 1))
        k.box((9, 21.6, z - 2), (14, 15, 3), "red petal rich", 2, turn=[-9.0, 0.0, 0.0], back=lambda f: f.seams(4, "red petal rich", 1), front=lambda f: f.metal(STEEL, 3, 0.02))
    # the crate at the stern, strapped
    k.box((3, 16, -60), (26, 16, 15), white, 4, 0.02, side=lambda f: (f.frame(IRON, 3, 1), f.rect(5, 0, 3, f.h, mark, 3)), top=lambda f: (f.frame(IRON, 3, 1), f.rect(4, 0, 3, f.h, mark, 3), f.rect(f.w - 7, 0, 3, f.h, mark, 3)), front=lambda f: (f.rect(0, 4, f.w, 1, DARK, 1), f.rect(11, 3, 5, 4, "bronze rich", 4)))
    # the motor behind it, on its bracket, with a ringed screw
    k.box((12, 12, -72), (8, 14, 10), DARK, 3, 0.02, top=lambda f: f.rect(2, 2, 4, 3, "glaze green rich", 6), back=lambda f: f.rect(1, 3, 6, 2, mark, 5))
    k.box((14.4, -5, -69), (3, 18, 5), STEEL, 3)
    k.drum((16, -5, -73), (5, 13), "z", DARK, 3, 6)
    k.drum((16, -5, -74), (7, 5), "z", "bronze rich", 5, 4)
    # a mast with a flag of plastic, and its lamps
    k.box((29, 22, -52), (2, 34, 2), STEEL, 4)
    k.box((29.6, 47, -62.5), (1, 8, 11), mark, 4)
    k.part = "glow"
    for x in (5, 23):
        k.box((x, 18, 57.6), (4, 3, 3), "lamp", 4)
    k.box((29, 56, -52), (2, 3, 2), "lamp", 5)


def rover_charger(k):
    # a post on a hazard plinth, its cable coiled on a hook, a green screen and a socket; the front is -z
    k.box((4, 0, 4), (24, 3, 24), DARK, 2, side=lambda f: f.stripes(0, 0, f.w, f.h))
    k.box((8, 3, 9), (16, 24, 14), "alumina rich", 4, 0.02, every=frame(STEEL, 4, 1), front=lambda f: (f.rect(3, 3, 10, 6, DARK, 1), f.rect(4, 4, 8, 4, "glaze green rich", 5), f.rect(3, 12, 10, 2, "ember rich", 4)))
    k.box((7, 27, 8), (18, 2, 16), STEEL, 4, 0.02)
    k.box((12, 6, 7.2), (8, 6, 2), DARK, 2, front=lambda f: f.rect(2, 1, 4, 4, "bronze rich", 4))
    k.box((13, 28.4, 13), (6, 3, 6), "glaze green rich", 6)
    k.drum((25.6, 17, 16), (3, 13), "x", "ember rich", 3, 5)
    k.drum((27.4, 17, 16), (3, 6), "x", DARK, 3, 4)
    k.box((24.6, 4.9, 11), (2, 9, 2), "ember rich", 3)
    k.box((19.4, 5, 8.6), (6, 2, 3), "ember rich", 3)


def methane_pump(k):
    # a squat steel body on skids, a glass sight tube with the amber liquid, hoses out of both sides and a frosted head
    k.box((4, 0, 4), (4, 3, 24), DARK, 2)
    k.box((24, 0, 4), (4, 3, 24), DARK, 2)
    k.box((5, 3, 5), (22, 15, 22), IRON, 4, 0.02, side=lambda f: f.frame(IRON, 4))
    k.box((12, 6, 4), (8, 9, 2), "terracotta rich", 4)
    for x in (-1, 27):
        k.drum((x if x > 0 else 0, 9, 16), (5, 8), "x", "copper rich" if "copper rich" in RAMPS else "copper", 3)
    k.drum((16, 18, 16), (9, 14), "y", STEEL, 5)
    k.drum((16, 27, 16), (3, 8), "y", DARK, 3)
    k.box((6, 18, 6), (5, 2, 5), "yellow petal rich", 3)


def fuel_works(k):
    # a steel body with the pump's hose out of both sides, a white oxygen drum beside an amber methane one, and a rack of orange canisters
    # it fills in front; the front is -z
    k.box((1, 0, 1), (30, 3, 30), DARK, 2, side=lambda f: f.stripes(0, 0, f.w, f.h))
    k.box((2, 3, 10), (28, 11, 20), IRON, 4, 0.02, every=frame(STEEL, 4, 1))
    for x in (0, 28):
        k.drum((x, 8, 20), (4, 8), "x", "copper", 3)
    k.drum((9, 14, 21), (15, 12), "y", "alumina rich", 5, every=lambda f: f.rect(0, 5, f.w, 2, "indigo rich", 5) if f.h > 12 else None)
    k.drum((23, 14, 21), (15, 12), "y", "terracotta rich", 4, every=lambda f: f.rect(0, 5, f.w, 2, "yellow petal rich", 4) if f.h > 12 else None)
    k.box((8, 29, 20), (16, 2, 2), "copper", 3)
    k.box((15, 14, 24), (2, 16, 2), "copper", 2)
    k.box((4, 3, 2), (24, 2, 8), STEEL, 4)
    for n in range(4):
        k.drum((7 + 6 * n, 5, 6), (8, 5), "y", "ember rich", 4)
        k.drum((7 + 6 * n, 13, 6), (2, 3), "y", DARK, 3)
    k.box((11, 8, 9.2), (10, 5, 1), DARK, 2, front=lambda f: (f.rect(1, 1, 5, 3, "glaze green rich", 5), f.rect(8, 1, 1, 1, "ember rich", 6)))


def plastic_works(k):
    # a hopper of soot over a banded furnace that glows through a slot, and a tray of white sheets it presses; the front is -z
    k.box((1, 0, 1), (30, 3, 30), DARK, 2, side=lambda f: f.stripes(0, 0, f.w, f.h))
    k.box((4, 3, 11), (24, 15, 18), IRON, 3, 0.02, every=lambda f: [f.rect(0, y, f.w, 1, STEEL, 4) for y in range(2, f.h, 4)], front=lambda f: f.rect(5, 6, 14, 2, "ember rich", 7))
    k.box((7, 18, 13), (18, 4, 14), STEEL, 4)
    for x, z, w, d in ((4, 10, 24, 2), (4, 28, 24, 2), (4, 12, 2, 16), (26, 12, 2, 16)):
        k.box((x, 22, z), (w, 8, d), "yellow petal rich", 3)
    k.box((6, 22, 12), (20, 5, 16), "soot sand", 2, 0.05)
    k.drum((29, 4, 25), (24, 5), "y", STEEL, 4)
    k.box((5, 3, 2), (22, 4, 9), STEEL, 4)
    for n in range(3):
        k.box((7 + n, 7 + 2 * n, 3), (17 - n, 1, 7), "alumina rich", 6 - n)
    k.box((24, 11, 10), (5, 6, 1), DARK, 2, front=lambda f: (f.rect(1, 1, 3, 2, "glaze green rich", 5), f.rect(1, 4, 1, 1, "ember rich", 6)))


def plume_catcher(k):
    # a wide cold hood over the mouth on four legs, fins round it, a drum for what has frozen to it on top
    for x in (3, 26):
        for z in (3, 26):
            k.box((x, 0, z), (3, 10, 3), DARK, 3)
    k.box((1, 9, 1), (30, 3, 30), STEEL, 6, side=lambda f: f.louvres(0, 0, f.w, f.h, STEEL, 5, 2))
    k.box((4, 12, 4), (24, 4, 24), STEEL, 5)
    k.box((7, 16, 7), (18, 3, 18), STEEL, 4)
    k.drum((16, 19, 16), (10, 14), "y", "alumina rich", 5)
    k.drum((16, 29, 16), (3, 6), "y", "copper", 2)


def wings(k):
    # amber film on aluminium ribs, folded either side of a harness
    k.box((13, 6, 14), (6, 18, 3), "leather" if "leather" in RAMPS else DARK, 2)
    for side in (-1, 1):
        for q in range(3):
            x = 16 + side * (3 + 4 * q)
            k.box((x - 2, 5 - q, 15 + 0.2 * q), (4, 21 + 2 * q, 1), "stained ice", 2, turn=[0.0, 0.0, side * -4.0 * q])
            k.box((x + side * 1.7 - 0.5, 4 - q, 14.8 + 0.2 * q), (1, 23 + 2 * q, 2), "alumina rich", 5, turn=[0.0, 0.0, side * -4.0 * q])


def apart(k):
    """No two boxes end in one plane (the engine's test): each a hair further out than the one before it."""
    k.boxes = [([v + 0.013 * n for v in at], *rest) for n, (at, *rest) in enumerate(k.boxes)]


def hover_body(k):
    """The player drone, facing +z: a cream hull with a wide dark visor, orange shoulders, four jet pods and two working arms."""
    hull, trim = "glint rich", "ember rich"
    k.box((7, 11, 7), (18, 12, 17), hull, 4, side=lambda f: (f.frame(hull, 4, 1), f.rect(0, f.h - 3, f.w, 1, trim, 4)), top=lambda f: f.frame(hull, 5, 2))
    k.box((9, 23, 9), (14, 4, 12), hull, 5, side=lambda f: f.rect(0, 3, f.w, 1, STEEL, 2), top=lambda f: f.louvres(3, 3, 8, 6, DARK, 2))
    # the visor: two eyes behind dark glass
    k.box((8.5, 14, 23.2), (15, 7, 2), DARK, 1, back=lambda f: (f.rect(0, 0, f.w, 1, DARK, 3), *[f.rect(x, 2, 3, 3, "indigo rich", 6) for x in (2, 10)], *[f.rect(x + 1, 3, 1, 1, "glint rich", 7) for x in (2, 10)]))
    # shoulders and the arms they carry: a cutter on the right, a gripper on the left
    for x in (2.6, 24.4):
        k.box((x, 13, 12), (5, 7, 8), trim, 3, 0.02, side=lambda f: f.frame(trim, 4, 1))
    for x in (3.6, 25.4):
        k.box((x, 9.4, 16), (3, 4, 9), STEEL, 3, side=lambda f: f.rect(0, 1, f.w, 1, STEEL, 5))
        k.box((x + 0.4, 8.6, 24.6), (2, 3, 8), IRON, 3)
    k.drum((26.8, 10.1, 32.4), (3, 6), "z", STEEL, 5, 4, back=lambda f: [f.set(q, 0, DARK, 1) for q in range(0, f.w, 2)])
    k.drum((26.8, 10.1, 35.1), (3, 3), "z", "acid rich", 4, 3)
    for x in (3.1, 6.3):
        k.box((x, 8.8, 32.3), (1, 3, 5), IRON, 5)
    # the jets it hangs on, a blue glow under each
    for x in (4.4, 22.6):
        for z in (3.2, 21.8):
            k.box((x, 6, z), (5, 6, 5), DARK, 3, side=lambda f: f.rect(0, 1, f.w, 1, trim, 4), foot=lambda f: f.rect(1, 1, 3, 3, "indigo rich", 7))
    k.box((10.5, 9.2, 5), (11, 3, 5), DARK, 2, front=lambda f: f.stripes(0, 0, f.w, f.h))
    # the pack behind with its radio mast
    k.box((10, 13, 3.6), (12, 8, 4), DARK, 3, front=lambda f: (f.frame(DARK, 4, 1), f.louvres(3, 2, 6, 4, DARK, 3)))
    k.box((21, 24, 8.5), (1, 11, 1), DARK, 4)
    k.box((20.5, 34.6, 8), (2, 2, 2), trim, 5)
    apart(k)


def hover_pad(k):
    """The player drone's pad: a low round plate, a lit ring on it, three clamps and a mast."""
    k.box((2, 0, 2), (28, 3, 28), DARK, 2, 0.02, side=lambda f: f.stripes(0, 0, f.w, f.h), top=lambda f: f.frame(IRON, 3, 2))
    k.drum((16, 2.6, 16), (3, 23), "y", "glint rich", 4, 6, side=lambda f: f.rect(0, 1, f.w, 1, "indigo rich", 6))
    k.drum((16, 5.2, 16), (1, 15), "y", DARK, 2, 6)
    k.box((14.5, 5.9, 9), (3, 1, 14), "ember rich", 4)
    k.box((9, 5.93, 14.5), (14, 1, 3), "ember rich", 4)
    for x, z in ((3.2, 3.2), (24.8, 3.2), (3.2, 24.8)):
        k.box((x, 3, z), (4, 5, 4), STEEL, 3, 0.02, top=lambda f: f.rect(1, 1, 2, 2, "ember rich", 5))
    k.box((25.4, 3, 25.4), (3, 11, 3), IRON, 3, 0.03, side=lambda f: f.rect(1, 2, 1, 6, "indigo rich", 6))
    k.box((25.9, 13.6, 25.9), (2, 2, 2), "indigo rich", 7)
    apart(k)


def hover_arm(k):
    """The player drone's cutting arm: an orange cuff, a steel boom, a toothed ring with a bright tip."""
    k.box((11, 0, 11), (10, 9, 10), "ember rich", 3, 0.02, side=lambda f: f.frame("ember rich", 4, 1))
    k.box((13, 8.6, 13), (6, 12, 6), STEEL, 3, side=lambda f: f.rect(2, 1, 2, 9, DARK, 2))
    k.drum((16, 20, 16), (5, 12), "y", STEEL, 5, 5, side=lambda f: [f.rect(q, 0, 1, 2, DARK, 1) for q in range(0, f.w, 2)])
    k.drum((16, 24.8, 16), (6, 6), "y", "acid rich", 4, 4)
    apart(k)


def work(sound, clip=None, light=None):
    """The state of a machine that runs: its sound, its clip, and a light (name, where in pixels, colour, strength)."""
    point = f'\n[[point]]\nname = "{light[0]}"\npart = "body"\nat = {[round(v / 4, 3) for v in light[1]]}\n' if light else ""
    clip = f'clip = "{clip}"\n' if clip else ""
    shine = f'light = {{ point = "{light[0]}", colour = "{light[2]}", strength = {light[3]} }}\n' if light else ""
    return f'{point}\n[[state]]\nname = "working"\n{clip}{shine}sound = "{sound}"\n'


def spin(part, axis, secs):
    """A clip "spin": the part once round its hinge in so many seconds."""
    turn = lambda q: [90 * q if a == axis else 0 for a in "xyz"]
    keys = "".join(f'  {{ part = "{part}", t = {round(secs * q / 4, 3)}, turn = {turn(q)} }},\n' for q in range(5))
    return f'\n[[clip]]\nname = "spin"\nlength = {secs}\nloop = true\nkey = [\n{keys}]\n'


def electrolyser(k):
    k.box((0, 0, 0), (32, 4, 32), DARK, 2)
    # two baths behind glass, bubbles rising off their plates, between three cast frames
    def bath(f):
        f.rect(0, 0, f.w, f.h, "indigo rich", 4)
        f.rect(0, 0, f.w, 3, "indigo rich", 6)
        for x in range(2, f.w - 1, 4):
            f.rect(x, 5, 1, f.h - 7, COPPER, 3)
        for _ in range(f.w * f.h // 22):
            f.set(k.rnd.randrange(f.w), k.rnd.randrange(4, f.h - 1), "glint rich", 6)

    k.box((3, 4, 4), (26, 17, 24), "indigo rich", 4, side=bath)
    for x in (0.3, 14, 27.7):
        k.box((x, 3.6, 2), (4, 20, 28), IRON, 3, side=lambda f: f.frame(IRON, 3, 1, False) if f.w > 8 else [f.set(1 + q % 2, 2 + q * 4, IRON, 6) for q in range(5)])
    k.box((0.8, 20.8, 2.6), (30, 3, 27), STEEL, 3)
    # a dome over each bath: hydrogen's red, oxygen's white, their pipes meeting nowhere
    for x, ramp, i in ((8.9, "red petal rich", 3), (23.1, "alumina rich", 5)):
        k.drum((x, 23.4, 18), (5, 11), "y", ramp, i, 4)
        k.drum((x, 28.2, 18), (2, 7), "y", ramp, i - 1, 3)
        k.box((x - 1, 23.3, 24.4), (2, 7, 2), COPPER, 3)
    # the bus bar that feeds the plates, on two porcelain feet
    for x in (6, 23):
        k.box((x, 23.2, 4.4), (3, 3, 3), "alumina rich", 4)
    k.box((3, 26, 4), (26, 2, 4), COPPER, 3, top=lambda f: [f.rect(x, 1, 2, 2, COPPER, 1) for x in (4, 21)])
    k.box((12.6, 5.4, 0.6), (7, 9, 2), DARK, 3, front=frame(DARK, 3, 1))
    dial(k, 13.4, 8, -0.6, 5)
    k.tail = work("vat.bubble", light=("glass", (16, 14, 1), "blue lamp", 0.5))


def airfilter(k):
    k.box((0, 0, 6), (32, 3, 20), DARK, 2)
    for x in (0.2, 27.8):
        k.box((x, 2.6, 7), (4, 27, 18), "alumina rich", 4, every=frame("alumina rich", 4, 1))
    for y in (2.8, 26.2):
        k.box((3.6, y, 7.2), (25, 4, 17), "alumina rich", 3)
    # the pleats, a fold every other pixel, seen from the front; a wire guard over them
    for q in range(8):
        k.box((4.3 + q * 3, 6.4, 9.4 + q % 2 * 0.7), (2, 20, 6), "glint rich", 6 - q % 2)
    k.box((4, 6.2, 11), (24, 20, 4), "coal lump rich", 1)
    for y in (12, 19):
        k.box((3.8, y, 8.4), (24, 1, 1), STEEL, 4)
    # behind them the fan, in a round mouth
    for a, b, w, h in ((4, 6, 24, 3), (4, 23.6, 24, 3), (3.9, 8, 3, 17), (25.1, 8, 3, 17)):
        k.box((a, b, 19), (w, h, 5), "alumina rich", 3)
    lamp(k, 29, 23, 6.4, "glaze green rich", 6)
    k.box((28.7, 7, 6.2), (2, 8, 1), DARK, 2)
    k.part = "fan"
    k.hinge["fan"] = (16, 16.4, 20)
    for q in range(3):
        k.box((6.5, 14.4, 19.6 + q * 0.2), (19, 4, 1), STEEL, 4 - q % 2, turn=[0.0, 18.0, 60.0 * q])
    k.drum((16, 16.4, 18.8), (4, 6), "z", "ember rich", 3, 3)
    k.tail = spin("fan", "z", 0.6) + work("fan.blow", clip="spin")


def flywheel(k):
    k.box((1, 0, 1), (30, 4, 30), DARK, 2, top=lambda f: f.frame(DARK, 3, 2))
    # the iron rotor in its drum of thin air, a port of glass on every side to see it by
    k.drum((16, 3.8, 16), (17, 28), "y", STEEL, 2, 4, side=lambda f: (f.rect(0, 1, f.w, 2, STEEL, 4), f.rect(0, f.h - 3, f.w, 2, STEEL, 4), f.rect(3, 6, f.w - 6, 6, "coal lump rich", 1), f.rect(3, 7, f.w - 6, 4, "bronze rich", 4), f.rect(3, 8, f.w - 6, 1, "bronze rich", 6)) if f.w < 14 else None)
    k.drum((16, 20.6, 16), (3, 30), "y", IRON, 4, 4)
    for q in range(8):
        r = math.radians(45 * q + 22.5)
        k.box((16 + 12.6 * math.cos(r) - 1, 23.2, 16 + 12.6 * math.sin(r) - 1), (2, 1, 2), STEEL, 6)
    # the motor that spins it up and draws it down again, and its two terminals
    k.drum((16, 23.4, 16), (6, 14), "y", COPPER, 2, 4, side=lambda f: f.louvres(0, 1, f.w, f.h - 2, COPPER, 2, 2))
    for x, ramp in ((7, "red petal rich"), (22, "coal lump rich")):
        k.box((x, 23.3, 2.8), (3, 4, 3), "alumina rich", 4)
        k.box((x + 0.6, 27, 3.3), (2, 2, 2), ramp, 3)
    # a post at the back that its signal light sits on (`glints::perch`: the highest level top that stands still)
    k.box((14, 23.4, 26), (4, 9, 4), DARK, 3, every=frame(DARK, 4, 1))
    # the end of the shaft, that turns while there is charge in it: a hub with four bronze vanes
    k.part = "shaft"
    k.hinge["shaft"] = (16, 30, 16)
    k.drum((16, 29, 16), (2, 6), "y", DARK, 4, 4)
    for q in range(4):
        r = math.radians(90 * q)
        k.box((16 + 4 * math.sin(r) - 1, 29.2 + q * 0.05, 16 + 4 * math.cos(r) - 2.5), (2, 1, 5), "bronze rich", 5, turn=[0.0, 90.0 * q, 0.0])
    k.tail = spin("shaft", "y", 0.8) + work("dynamo.hum", clip="spin")


def lean(name, axis, most=60, secs=4.0):
    """A clip and its state of one name: the panel leaned from `-most` degrees to `most` about an axis, for the client to hold where the sun is."""
    turn = lambda d: [d if a == axis else 0 for a in "xyz"]
    keys = "".join(f'  {{ part = "panel", t = {secs * q / 4}, turn = {turn(most * (q - 2) / 2)} }},\n' for q in range(5))
    return f'\n[[clip]]\nname = "{name}"\nlength = {secs}\nloop = false\nkey = [\n{keys}]\n\n[[state]]\nname = "{name}"\nclip = "{name}"\n'


def tracker(k):
    k.box((8, 0, 8), (16, 2, 16), IRON, 2, top=lambda f: (f.frame(IRON, 3, 1), [f.set(x, y, STEEL, 6) for x in (2, 13) for y in (2, 13)]))
    k.box((11, 1.8, 11), (10, 3, 10), "alumina rich", 3)
    k.drum((16, 4.4, 16), (13, 5), "y", "alumina rich", 4, 4)
    # the box of its motor on the post, an orange cable down to the foot
    k.box((12.6, 7, 9.6), (7, 6, 4), DARK, 3, front=lambda f: (f.frame(DARK, 4, 1), f.rect(4, 2, 1, 1, "glaze green rich", 7)))
    k.box((14.4, 2.4, 10.4), (1, 5, 1), "ember rich", 4)
    k.drum((16, 16.6, 16), (3, 7), "y", STEEL, 3, 4)
    k.part = "panel"
    k.hinge["panel"] = (16, 20, 16)

    def cells(f):
        f.metal("indigo rich", 2)
        # (sixteen cells with their corners cut, each with two bright wires)
        for x in range(1, f.w, 7):
            f.rect(x, 0, 1, f.h, "glint rich", 5)
            f.rect(x + 3, 0, 1, f.h, "indigo rich", 4)
        for y in range(1, f.h, 7):
            f.rect(0, y, f.w, 1, "glint rich", 5)
        f.frame("bronze rich", 5, 1, False)
    # the knuckle it leans on, two rails under it, and the panel
    k.box((14, 18.6, 14), (4, 4, 4), COPPER, 3)
    for z in (7, 23):
        k.box((3, 21.2, z), (26, 1, 2), STEEL, 4)
    k.box((15, 21.4, 4), (2, 1, 24), STEEL, 3)
    k.box((1, 22.4, 1), (30, 1, 30), "bronze rich", 4, top=cells, foot=lambda f: (f.metal("alumina rich", 4), f.frame("bronze rich", 3, 1, False)))
    points = "".join(f'\n[[point]]\nname = "{n}"\npart = "panel"\nat = [0.0, {y}, 0.0]\n' for n, y in (("knuckle", 0.0), ("face", 2.0)))
    k.tail = points + lean("sun x", "z") + lean("sun z", "x")


# A windmill blade from the hub to its tip, in pixels: how far its leading edge (left) and its trailing edge lie from the pitch axis at these
# heights, and how thick it is. A middle narrows by `engine::links::TAPER`, and the game draws the next one that much smaller.
SHOULDER, TAPER = (-5.0, 12.0), 0.92
WHITE = "alumina rich"


def skin(k, y0, y1, a, b, thick):
    """One stretch of a blade: its leading edge from a[0] to b[0], its trailing edge from a[1] to b[1]; a thick nose and spar, a thin tail."""
    plain = lambda i: lambda f: f.rect(0, 0, f.w, f.h, WHITE, i)
    long, least = y1 - y0, min(a[1] - a[0], b[1] - b[0])
    tail = max(1, round(thick * 0.5))
    for side, share, z, shade in ((0, 0.45, thick, 7), (1, 0.62, tail, 6)):
        w = max(1, round(least * share))
        t = math.atan2(a[side] - b[side], long)
        # (its edge through the middle of that side, the box turned about its own middle)
        inward = (1 if side == 0 else -1) * w / 2
        cx, cy = (a[side] + b[side]) / 2 + inward * math.cos(t), (y0 + y1) / 2 + inward * math.sin(t)
        h = max(1, round(long / math.cos(t) + 0.6))
        k.box((16 + cx - w / 2, cy - h / 2, 16 - z / 2), (w, h, z), WHITE, shade, turn=(0.0, 0.0, math.degrees(t)), every=plain(shade))
    # (where they lean apart, what lies between them: steps that end under the two)
    if abs((b[1] - b[0]) - (a[1] - a[0])) > 2:
        n = max(1, round(long / 3))
        for q in range(n):
            ends = [[a[j] + (b[j] - a[j]) * (q + e) / n for j in (0, 1)] for e in (0, 1)]
            lo, hi = max(e[0] for e in ends) + 0.7, min(e[1] for e in ends) - 0.7
            if hi - lo >= 1:
                w, h = round(hi - lo), max(1, math.ceil(long / n + 0.5))
                k.box(((lo + hi - w) / 2 + 16, y0 + long * q / n - 0.5, 16 - tail / 2 + 0.05), (w, h, tail), WHITE, 6, every=plain(6))


def neck(k, y1, wide=8):
    k.drum((16, 0, 16), (y1, wide), "y", WHITE, 7, 4, side=lambda f: f.rect(0, 0, f.w, f.h, WHITE, 7), top=lambda f: f.rect(0, 0, f.w, f.h, WHITE, 7), foot=lambda f: f.rect(0, 0, f.w, f.h, WHITE, 6))


def narrower(e, by):
    return tuple(v * by for v in e)


def bladeroot(k):
    neck(k, 10)
    skin(k, 6, 20, (-3.6, 3.0), (-5.2, 12.8), 5)
    skin(k, 19, 32, (-5.2, 13.0), SHOULDER, 4)


def blademiddle(k):
    skin(k, 0, 32, SHOULDER, narrower(SHOULDER, TAPER), 4)


def bladetip(k, foot=0, s=SHOULDER):
    skin(k, foot, 16, s, narrower(s, 0.8), 4)
    skin(k, 15, 25, narrower(s, 0.8), (-3.0, 5.2), 4)
    skin(k, 24, 31, (-3.0, 5.2), (-1.6, 1.0), 3)


def bladealone(k):
    neck(k, 5, 6)
    skin(k, 3, 10, (-2.6, 2.0), (-4.0, 8.6), 4)
    bladetip(k, 9, (-4.0, 9.0))


def radiator(k):
    # water runs through a copper box low and one high, and down between them through upright fins; a pipe's collar on every side
    PIPE = "pipe copper"
    for y in (2, 26):
        k.box((3, y, 3), (26, 4, 26), PIPE, 1, side=lambda f: f.rect(0, 1, f.w, 1, PIPE, 3))
    k.box((7, 5.6, 5), (18, 21, 22), "coal lump rich", 1)
    for q in range(10):
        k.box((2 + q * 3, 5.8, 1.4), (1, 21, 29), PIPE, 3, front=lambda f: f.rect(0, 0, f.w, f.h, PIPE, 5), back=lambda f: f.rect(0, 0, f.w, f.h, PIPE, 5), left=lambda f: f.seams(7, PIPE, 1), right=lambda f: f.seams(7, PIPE, 1))
    ring = lambda f: (f.frame(PIPE, 3, 2, False), f.rect(2, 2, f.w - 4, f.h - 4, "coal lump rich", 0))
    k.box((10, 0, 10), (12, 32, 12), PIPE, 2, top=ring, foot=ring)
    k.box((10, 10, 0), (12, 12, 32), PIPE, 2, front=ring, back=ring)
    k.box((0, 10, 10), (32, 12, 12), PIPE, 2, left=ring, right=ring)


def podpad(k):
    # a strong box on four feet: a ringed plate on top for the pod to land on, a hatch on each side for what is asked
    k.box((2, 2, 2), (28, 24, 28), DARK, 3, side=lambda f: (f.frame(DARK, 3, 2), f.rect(6, 7, 16, 12, "coal lump rich", 1), f.louvres(7, 8, 14, 10, STEEL, 3)))
    for x in (0.4, 25.6):
        for z in (0.4, 25.6):
            k.box((x, 0, z), (6, 27, 6), STEEL, 3, every=frame(STEEL, 3, 1))

    def plate(f):
        f.frame(STEEL, 3, 1, False)
        f.stripes(1, 1, f.w - 2, 3), f.stripes(1, f.h - 4, f.w - 2, 3), f.stripes(1, 4, 3, f.h - 8), f.stripes(f.w - 4, 4, 3, f.h - 8)
        for y in range(f.h):
            for x in range(f.w):
                r = math.hypot(x + 0.5 - f.w / 2, y + 0.5 - f.h / 2)
                if 8 <= r < 10:
                    f.set(x, y, "yellow petal rich", 3)
                elif r < 2.2:
                    f.set(x, y, "glint rich", 6)

    k.box((0, 27, 0), (32, 5, 32), STEEL, 3, top=plate, side=lambda f: f.rect(0, 2, f.w, 1, STEEL, 1))
    k.box((12, 24, 0.8), (8, 2, 30), "yellow petal rich", 3)
    k.box((0.8, 24, 12), (30, 2, 8), "yellow petal rich", 3)


def bulb(state):
    # a frosted bulb in a brass socket under an iron cage: grey off, amber short of power, warm white lit
    def draw(k):
        k.box((7, 0, 7), (18, 3, 18), IRON, 4, top=frame(IRON, 4, 1))
        k.drum((16, 2.6, 16), (3, 13), "y", DARK, 3, 4)
        k.drum((16, 5.4, 16), (5, 8), "y", "bronze rich", 4, 4, side=lambda f: [f.rect(0, y, f.w, 1, "bronze rich", 2) for y in (1, 3)])
        for x, z in ((8, 15), (22, 15), (15, 8), (15, 22)):
            k.box((x, 3, z), (2, 26, 2), IRON, 3)
        k.box((8.1, 28.4, 15.1), (16, 2, 2), IRON, 4)
        k.box((15.1, 28.5, 8.1), (2, 2, 16), IRON, 4)
        k.part = "body" if state == "off" else "glow"
        ramp, i = {"off": ("alumina rich", 1), "dim": ("ember rich", 5), "lit": ("lamp", 3)}[state]
        for y, high, wide, up in ((10.2, 2, 7, 0), (12, 3, 10, 0), (14.8, 8, 12, 1), (22.6, 2, 9, 0), (24.4, 1, 6, 0)):
            k.drum((16, y, 16), (high, wide), "y", ramp, i + up, 4)
        k.part = "body"
        if state != "off":
            glow = "lamp glow" if state == "lit" else "lamp glow dim"
            k.tail = f'\n[[point]]\nname = "bulb"\npart = "body"\nat = [4.0, 4.6, 4.0]\n\n[[state]]\nname = "placed"\neffects = [{{ effect = "{glow}", point = "bulb" }}]\n'
    return draw


def desk(lit):
    # a console to walk round: whichever way it was put down, a screen looks at who comes
    def draw(k):
        k.box((3, 0, 3), (26, 3, 26), DARK, 2)
        k.box((5, 2.6, 5), (22, 14, 22), STEEL, 3, side=lambda f: (f.frame(STEEL, 3, 1), f.rect(f.w // 2, 1, 1, f.h - 2, STEEL, 1), f.rect(f.w // 2 - 4, 6, 2, 4, IRON, 5), f.rect(f.w // 2 + 3, 6, 2, 4, IRON, 5)))

        # (keys round the edge in two rows, some coloured)
        def keys(f):
            f.frame(DARK, 3, 1, False)
            for y in range(1, f.h - 2, 3):
                for x in range(1, f.w - 2, 3):
                    if 6 <= x <= f.w - 9 and 6 <= y <= f.h - 9:
                        continue
                    c = f.rnd.random()
                    f.rect(x, y, 2, 2, *(("red petal rich", 3) if c < 0.08 else ("yellow petal rich", 3) if c < 0.18 else ("verdigris rich", 4) if c < 0.28 and lit else ("alumina rich", 4)))

        k.box((0, 16, 0), (32, 3, 32), DARK, 3, top=keys)

        # the tether on a screen: Terra's edge below, a line up, the cabin on it; beside it lines of numbers
        def screen(f):
            f.frame(DARK, 2, 1, False)
            f.rect(1, 1, f.w - 2, f.h - 2, "indigo rich" if lit else "coal lump rich", 1)
            if lit:
                w = f.w - 6
                for x in range(1, w):
                    e = f.h - 4 + round((x + 0.5 - w / 2) ** 2 / 16)
                    f.rect(x, min(e, f.h - 2), 1, max(0, f.h - 1 - e), "verdigris rich", 4)
                f.rect(w // 2, 2, 1, f.h - 5, "glint rich", 6)
                f.rect(w // 2 - 1, 4, 3, 2, "yellow petal rich", 4)
                for y in range(2, f.h - 1, 2):
                    f.rect(w, y, f.rnd.randrange(2, 5), 1, "verdigris rich", 5)

        k.part = "glow" if lit else "body"
        k.box((6.5, 18.6, 6.5), (19, 12, 19), DARK, 2, side=screen)
        k.part = "body"
        k.box((5.5, 30, 5.5), (21, 2, 21), STEEL, 3, top=frame(STEEL, 3, 1))
        if lit:
            k.tail = '\n[[point]]\nname = "screen"\npart = "body"\nat = [4.0, 6.5, 1.0]\n\n[[state]]\nname = "placed"\nlight = { point = "screen", colour = "blue lamp", strength = 0.3 }\n'

    return draw


MODELS = {
    "electric lamp": ("a frosted bulb, grey, in a brass socket under an iron cage", bulb("off")),
    "electric lamp dim": ("the same short of power, its bulb amber", bulb("dim")),
    "electric lamp lit": ("the same lit, its bulb warm white", bulb("lit")),
    "radiator": ("upright copper fins between two water boxes, a pipe's collar on every side", radiator),
    "pod pad": ("a steel box on four posts under a ringed landing plate, a hatch on each side", podpad),
    "elevator desk": ("a console to walk round: keys on its rim, a dark screen on each side", desk(False)),
    "elevator control desk": ("a console to walk round: keys on its rim, the tether on a lit screen on each side", desk(True)),
    "windmill blade root": ("a white blade's root, round at the hub and flaring to its shoulder", bladeroot),
    "windmill blade middle": ("a stretch of a white blade: thick nose, thin trailing edge, a little narrower at its far end", blademiddle),
    "windmill blade tip": ("a white blade's end, drawn in to a rounded tip", bladetip),
    "windmill blade": ("one short white blade: a round neck, a shoulder, a rounded tip", bladealone),
    "electrolyser": ("two glass baths of bubbling water between iron frames, a red and a white gas dome and a copper bar on top", electrolyser),
    "air filter": ("a white frame with a pleated filter in front (-z), a fan in its back", airfilter),
    "solar tracker": ("a blue panel in a gold frame on a white post, leaned after the sun by the client", tracker),
    "electric flywheel": ("a round steel drum with its bronze rotor behind glass, a copper motor on its lid", flywheel),
    "bloomery": ("a square stack of clay brick, its two top courses drawn in, a tapping hole at its foot (-z), charcoal in its open throat", bloomery),
    "player drone": ("a low striped pad, a lit ring and an orange cross on it, clamps and a small mast", hover_pad),
    "player drone body": ("a cream hull on four jets, two blue eyes behind dark glass, orange shoulders, a cutter and a gripper", hover_body),
    "drone arm": ("an orange cuff, a steel boom, a toothed ring with a bright tip", hover_arm),
    "deuterium": ("a hooped flask of heavy hydrogen, violet", flask("heavy ice", 3)),
    "flux mast": ("a tall coil on a braced foot, a bright ball at its tip", mast),
    "ice borer": ("a leaning yellow derrick with a glowing crown on its string", iceborer),
    "isotope column": ("a tall hooped steel tower, copper pipes up its back, a violet glass in front", column),
    "boat": ("a white open boat with an orange stripe, two red seats one behind the other and a crate at its stern, facing +z", boat),
    "rover": ("a white buggy with two red seats, a solar panel for a roof and a crate on its back, facing +z", rover),
    "hot vent": ("a black smoker with glowing mouths, two metres tall", hot_vent),
    "small vent": ("three knee-high chimneys with white lips", small_vent),
    "tube worms": ("a clump of white tubes with red plumes", tube_worms),
    "glow mat": ("a low glowing mat with a fringe", glow_mat),
    "sea lantern": ("violet lamps on thin stalks", sea_lantern),
    "pearl shell": ("an open shell with a pearl", pearl_shell(False)),
    "great pearl shell": ("a shell as wide as a man's arms, three pearls in it", pearl_shell(True)),
    "lantern jelly": ("a bell of violet light with strings", lantern_jelly),
    "glass fish": ("a hand of glass with a line of light on each flank", glass_fish),
    "comb jelly": ("an oval with eight rows of coloured light", comb_jelly),
    "deep one head": ("a black head with two small eyes", deep_one("head")),
    "deep one body": ("a black length of body, a dim lamp on each flank", deep_one("body")),
    "deep one tail": ("a black tail", deep_one("tail")),
    "nacre": ("three shards of mother-of-pearl", nacre),
    "nacre plate": ("a titanium plate under a sheet of nacre", nacre_plate),
    "vent turbine": ("a white dome on four feet, a throat under it and bronze blades behind louvres", vent_turbine),
    "diving craft": ("a round yellow diving craft with two seats under a cage of ribs, a fan on each side, facing +z", diver("yellow petal rich", 4, "coal lump rich", 2, IRON, 4)),
    "titanium diving craft": ("the same in white titanium with an orange belt", diver("alumina rich", 5, "ember rich", 4, STEEL, 5)),
    "nacre diving craft": ("the same in mother-of-pearl with a violet belt", diver("glint rich", 5, "heavy ice", 5, "bronze rich", 5)),
    "iridium diving craft": ("the same in dark bright iridium with a red belt", diver("coal lump rich", 5, "ember rich", 3, "glint rich", 6)),
    "magnet diving craft": ("the same in blue steel with copper coils round it", diver("indigo rich", 4, "bronze rich", 6, COPPER, 5)),
    "diamond diving craft": ("the same in clear pale diamond with a gold belt", diver("heavy ice", 6, "yellow petal rich", 5, "glint rich", 7)),
    "black ice": ("three black shards, hot along their edges", black_ice),
    "rover charger": ("a white post with a green screen, an orange cable coiled at its side", rover_charger),
    "methane pump": ("a squat pump on skids with a hose either side", methane_pump),
    "fuel works": ("a steel body with a white and an amber drum on top and four orange canisters it fills in front (-z)", fuel_works),
    "plastic works": ("a banded furnace under a yellow hopper of soot, with a tray of white plastic sheets in front (-z)", plastic_works),
    "plume catcher": ("a wide cold hood on four legs under a drum", plume_catcher),
    "wings": ("amber film on light ribs, folded on a harness", wings),
    "airship wheel": ("a bench with red cushions behind a ship's wheel, a lantern at its side", airwheel),
    "balloon burner": ("a copper firebox in a brass frame, a flame in its horns", burner),
    "airship engine": ("a small boiler lying down, its firebox lit, a cylinder and a red flywheel", airengine),
    "airship propeller": ("four wooden blades wider than their block, on an iron gearbox", propeller),
    "airship propeller mount": ("the same without its blades, while they turn", mount),
    "airship blades": ("the blades alone, their axle up", spinning),
    "hydrogen valve": ("two blue bottles and a red wheel on a brass spout", valve),
    "gauge": ("a round dial in a copper case, a drop on its face, its low end red", wall_dial(["..#..", ".###.", ".###."], 2, COPPER)),
    "height dial": ("a round dial in a steel case, a hill on its face", wall_dial(["..#..", ".###.", "#####"], 1, STEEL)),
    "speed dial": ("a round dial in a bronze case, two arrowheads on its face", wall_dial(["#.#..", ".#.#.", "#.#.."], 0, "bronze rich")),
    "air dial": ("a round dial in a green case, three bubbles on its face, its low end red", wall_dial(["bb...", "bb.b.", "..b.b"], 2, "verdigris rich")),
    "horizon ball": ("a ball half blue, half brown in a bronze ring on a stand", horizon),
    "nav table": ("a steel table with a lit chart, a globe over it: one for each world, the game shows the one it goes to", nav_table),
    "landing leg": ("a white tube with an orange ring, a ram on each side, a hose", leg),
    "landing foot": ("a wide striped dish on a sprung ankle, under a leg", foot),
    "folded landing leg": ("a leg drawn up, its dish close under the hull", folded_leg),
    "side thruster": ("a small bell lying on its side on a steel plate, four copper feed pipes", thruster),
    "fuel tank": ("a white drum in steel rims with a level glass and a valve; tanks side by side draw as one, rounded at its corners", tank),
    "cargo loader": ("a steel chest on a hazard plinth, yellow arrows up", cargo("yellow petal rich", True)),
    "cargo unloader": ("a steel chest on a hazard plinth, green arrows down", cargo("glaze green rich", False)),
    "fuel loader": ("a steel cabinet on a hazard plinth, a hose on its reel, two canisters in their cradle", loader),
    "shredder": ("a yellow hopper on a steel body, two toothed drums in its mouth that turn into each other", shredder),
    "enriched uranium": ("a dark button, green on top", button),
    "fuel pellet": ("four black pellets", pellets),
    "uranium rod": ("three steel tubes in brass spacers", rod(False)),
    "spent uranium rod": ("the same burnt dark in rusted spacers", rod(True)),
    "plutonium": ("a warm slug on a striped lead tray", plutonium),
    "industrial diamond": ("five small pale blue stones", stones),
    "diamond drill bit": ("a steel shank, its crown set with diamond", bit),
    "quarry": ("a yellow excavator on tracks, a bucket wheel on its boom", quarry),
    "tunnel borer": ("a round shield with a toothed cutter head wider than itself, a panel at its back", borer),
    "bucket elevator": ("a frame with a chain of steel buckets, up one side and down the other", elevator),
    "silo": ("a banded steel drum on four feet, a slit of glass on each side", silo),
    "fuel tanker": ("a white tank with an orange band, an engine under it and a docking collar on top", tanker),
    "automatic switch": ("a pale box with a lamp of each colour and a dark tray for what it counts, its green lit", auto(True)),
    "automatic switch off": ("the same with its red lit", auto(False)),
    "funnel": ("a copper throat on plank sides, wide at the chest and narrow over the belt, yellow arrows from the chest", funnel(False)),
    "funnel in": ("the same the other way: its wide mouth to the belt, its neck in the chest", funnel(True)),
    "belt tunnel": ("the way into a belt tunnel: iron sides, a rubber belt that goes down into the dark under a striped lid", tunnel(False)),
    "belt tunnel out": ("the way out of a belt tunnel: the belt comes up from under its striped lid", tunnel(True)),
    "electric rail": ("steel rails on iron sleepers, three copper coils between them", track(False)),
    "station rail": ("the same with a dark plate of yellow arrows and a lamp post on each side", track(True)),
    "diesel generator": ("a yellow set on skids: an iron engine with four heads, a grille, an exhaust, a red tank", diesel),
    "steam plant interface": ("a riveted front: a firebox door, the boiler drum's end, a feed pipe and pump, a dial", steam(False)),
    "uranium reactor interface": ("a pale lead-edged front: a round plug with a yellow wheel, hazard stripes, two slits of thick glass", reactor(False)),
    "battery rack": ("six lead-acid batteries on two shelves, bus bars across, four lamps", rack),
    "grid transformer": ("an oil tank with fins, three porcelain bushings, an oil drum on top", transformer),
    "radioisotope generator": ("a dark finned can with a warm cap", rtg),
}



# Models that are another's shape in other colours: the model they are drawn from, what they are, and which ramp becomes which.
TINTS = {
    "composite helmet": ("steel helmet", "steel's shape in dark composite, trimmed yellow", {"steel rich": "chip rich", "bronze rich": "acid rich", "red petal rich": "acid rich"}),
    "composite chestplate": ("steel chestplate", "steel's shape in dark composite, trimmed yellow", {"steel rich": "chip rich", "bronze rich": "acid rich"}),
    "composite leggings": ("steel leggings", "steel's shape in dark composite, trimmed yellow", {"steel rich": "chip rich", "bronze rich": "acid rich"}),
    "composite boots": ("steel boots", "steel's shape in dark composite, trimmed yellow", {"steel rich": "chip rich", "bronze rich": "acid rich"}),
    "diamond drill": ("electric drill", "the electric drill in yellow, its bit set with diamond", {"wrought iron rich": "acid rich", "bronze rich": "wrought iron rich", "glint rich": "indigo rich"}),
    "heavy battery pack": ("battery pack", "the battery pack in green steel", {"bakelite rich": "glaze green rich"}),
}


def tint(name):
    """The model a row of TINTS names, its painting's colours moved ramp for ramp."""
    src, what, to = TINTS[name]
    text = (ROOT / f"data/models/{src}.toml").read_text(encoding="utf-8").splitlines()
    k = next(i for i, l in enumerate(text) if not l.startswith("#"))
    head = [f"# {name} (a draft of Claude's, listed in data/drafts.txt; {src}'s, tinted by tools/box-models.py), painted boxes at 32 px a metre:", f"# {what}"]
    (ROOT / f"data/models/{name}.toml").write_text("\n".join(head + text[k:]) + "\n", encoding="utf-8", newline="\n")
    im = Image.open(ROOT / f"data/models/{src}.png").convert("RGBA")
    # (each colour as the nearest step of a ramp that changes, if it is near one)
    steps = [(c, b, round(i * (len(RAMPS[b]) - 1) / (len(RAMPS[a]) - 1))) for a, b in to.items() for i, c in enumerate(RAMPS[a])]

    def swap(p):
        d, b, i = min((sum((x - y) ** 2 for x, y in zip(c, p)), b, i) for c, b, i in steps)
        return (*RAMPS[b][i], p[3]) if p[3] and d < 60 else p

    out = Image.new("RGBA", im.size)
    out.putdata([swap(im.getpixel((x, y))) for y in range(im.height) for x in range(im.width)])
    out.save(ROOT / f"data/models/{name}.png")
    drafts = ROOT / "data/drafts.txt"
    have = drafts.read_text(encoding="utf-8")
    for e in ("toml", "png"):
        if f"data/models/{name}.{e}\n" not in have:
            have += f"data/models/{name}.{e}\n"
    drafts.write_text(have, encoding="utf-8", newline="\n")


def panel(ramp, i, rust, *marks):
    def draw(f):
        f.metal(ramp, i, rust)
        f.frame(ramp, i + 1)
        for m in marks:
            m(f)
    return draw


def cross(f):
    for a in range(5, 27):
        for b in (a, 31 - a):
            f.set(a, b, IRON, 5)
            f.set(a, b + 1, IRON, 1)


def pipes(f):
    for y in (9, 20):
        f.rect(0, y - 1, 32, 1, IRON, 0)
        for q, i in enumerate((3, 2, 1)):
            f.rect(0, y + q, 32, 1, "copper", i)
        f.rect(0, y + 3, 32, 1, IRON, 0)
        for x in (4, 26):
            f.rect(x, y - 1, 2, 5, IRON, 5)


def bars(f):
    f.rect(4, 4, 24, 24, DARK, 1)
    for q in range(3):
        for a, i in enumerate((6, 5, 4, 3)):
            f.rect(4, 6 + q * 7 + a, 24, 1, "alumina rich", i)
    for x in (9, 21):
        f.rect(x, 4, 2, 24, "bakelite rich", 2)


def bolts(f):
    f.rect(5, 15, 22, 1, LEAD, 0)
    f.rect(15, 5, 1, 22, LEAD, 0)
    for x in (7, 22):
        for y in (7, 22):
            f.rect(x, y, 3, 3, LEAD, 4)
            f.rect(x + 1, y + 1, 2, 2, LEAD, 1)


def ground(ramp, blots, flecks=(), cracks=0, seam=None):
    """Ground that tiles: soft blots of light and dark, `flecks` of other colours (ramp, step, how many, how large), `cracks` winding across it."""
    def draw(f):
        rnd, n = f.rnd, 32
        far = lambda a, b: min(abs(a - b), n - abs(a - b))
        spots = [(rnd.random() * n, rnd.random() * n, rnd.uniform(*blots), rnd.choice((-1, 1))) for _ in range(26)]
        for y in range(n):
            for x in range(n):
                v = sum(s * max(0.0, 1 - math.hypot(far(x, a), far(y, b)) / r) for a, b, r, s in spots)
                f.set(x, y, ramp, 2 + max(-1, min(1, round(v * 1.1 + rnd.uniform(-0.42, 0.42)))))
        for _ in range(cracks):
            x, y, a = rnd.random() * n, rnd.random() * n, rnd.random() * math.tau
            for _ in range(rnd.randrange(12, 30)):
                f.set(int(x) % n, int(y) % n, *(seam or (ramp, 0)))
                f.set(int(x + 1) % n, int(y + 1) % n, ramp, 4)
                a += rnd.uniform(-0.5, 0.5)
                x, y = x + math.cos(a), y + math.sin(a)
        for r, i, count, size in flecks:
            for _ in range(count):
                x, y = rnd.randrange(n), rnd.randrange(n)
                for _ in range(size):
                    f.set(x % n, y % n, r, i + rnd.choice((0, 0, 1)))
                    x, y = x + rnd.choice((-1, 0, 1)), y + rnd.choice((-1, 0, 1))
    return draw


def spinifex(f):
    """Komatiite: long crystal blades lying every way."""
    ground("komatiite", (3, 7))(f)
    for _ in range(26):
        x, y, a = f.rnd.random() * 32, f.rnd.random() * 32, f.rnd.random() * math.tau
        i = f.rnd.choice((0, 3, 4, 4))
        for _ in range(f.rnd.randrange(6, 14)):
            f.set(int(x) % 32, int(y) % 32, "komatiite", i)
            x, y = x + math.cos(a), y + math.sin(a)


def strata(ramp, beds, seam):
    """Rock laid down bed on bed, three paintings side by side that join each other left and right. `beds`: (first row, shade) from the top;
    `seam`: the (ramp, shade) of the dark line that breaks off and starts again where a darker bed begins. A bed's foot sways, but not at a painting's edge."""
    def draw(f):
        rnd, tops = f.rnd, [y for y, _ in beds]
        for v in range(f.w // 32):
            sway = []
            for _ in beds:
                a, b, p, q = rnd.uniform(0.6, 1.5), rnd.uniform(0.2, 0.7), rnd.choice((1, 1, 2)), rnd.choice((-1, 1))
                sway.append([round(q * (a * math.sin(math.pi * p * x / 31) + b * math.sin(math.pi * 3 * x / 31))) for x in range(32)])
            # (the first bed's top is the painting's own: it goes round to the last one's foot)
            sway[0] = [0] * 32
            for x in range(32):
                for y in range(32):
                    k = max((n for n in range(len(beds)) if y >= tops[n] + sway[n][x]), default=0)
                    top = y == tops[k] + sway[k][x]
                    f.set(v * 32 + x, y, ramp, beds[k][1] + top)
            # grain: long thin streaks along the bed, few of them
            for _ in range(18):
                x, y, n, d = rnd.randrange(32), rnd.randrange(32), rnd.randrange(3, 10), rnd.choice((-1, -1, 1))
                k = max((n for n in range(len(beds)) if y >= tops[n] + sway[n][x]), default=0)
                for a in range(x, min(32, x + n)):
                    f.set(v * 32 + a, y, ramp, beds[k][1] + d)
            for k in [k for k in range(1, len(beds)) if beds[k][1] < beds[k - 1][1]]:
                x = rnd.randrange(-6, 8)
                while x < 32:
                    n = rnd.randrange(6, 20)
                    for a in range(max(0, x), min(32, x + n)):
                        f.set(v * 32 + a, tops[k] + sway[k][a] - 1, *seam)
                    x += n + rnd.randrange(8, 22)
    draw.paintings = 3
    return draw


def seeping(rock):
    """A rock's own three paintings with oil in them: it stands in the pores and has crept out from there, brown at the rim, black and wet within."""
    def draw(f):
        im = Image.open(ROOT / f"data/textures/{rock}.png").convert("RGB")
        rnd = f.rnd
        # (pools near a painting's edge are in all three, so they join; the ones within are each painting's own)
        pool = lambda x, y, r: (x, y, r, rnd.uniform(1.0, 1.7), [rnd.uniform(0, 6.28) for _ in range(2)])
        shared = [pool(rnd.uniform(-3, 3) % 32, rnd.uniform(0, 32), rnd.uniform(1.2, 2.1)) for _ in range(2)] + [pool(rnd.uniform(0, 32), rnd.uniform(-3, 3) % 32, rnd.uniform(1.2, 2.1))]
        for v in range(3):
            own = [pool(rnd.uniform(8, 24), rnd.uniform(6, 26), rnd.uniform(2.0, 5.2)) for _ in range(3)]
            for y in range(32):
                for x in range(32):
                    f.px[y][v * 32 + x] = im.getpixel((v * 32 + x, y))
                    deep = -9.0
                    for a, b, r, long, (p, q) in shared + own:
                        dx, dy = (x - a + 16) % 32 - 16, (y - b + 16) % 32 - 16
                        t = math.atan2(dy, dx)
                        deep = max(deep, r * (1 + 0.22 * math.sin(2 * t + p) + 0.10 * math.sin(3 * t + q)) - math.hypot(dx / long, dy))
                    if deep > 1.1:
                        f.set(v * 32 + x, y, "coal lump rich", 1 if deep < 2.2 else 0)
                    elif deep > 0.2:
                        f.set(v * 32 + x, y, "dark sulfur", 0)
                    elif deep > -0.8:
                        f.set(v * 32 + x, y, "limestone", 0)
            # a wet glint on the widest
            for a, b, r, _, _ in shared + own:
                for d in range(3 if r > 2.8 else 0):
                    f.set(v * 32 + (round(a - r * 0.4) + d) % 32, round(b - r * 0.35) % 32, "coal lump rich", 5 - d)
    draw.paintings = 3
    return draw


# Walls: 32 px, the same on every side.
TEXTURES = {
    "sulfur ground": ground("sulfur", (2, 6), [("sulfur frost", 2, 12, 2), ("dark sulfur", 2, 9, 2)]),
    "sulfur frost": ground("sulfur frost", (4, 10), [("sulfur", 3, 7, 2)]),
    "red sulfur": ground("red sulfur", (2, 6), [("sulfur", 1, 10, 2), ("dark sulfur", 0, 8, 2)]),
    "dark sulfur": ground("dark sulfur", (2, 6), [("sulfur", 1, 7, 2), ("dark sulfur", 0, 9, 3)]),
    "sulfur rock": strata("sulfur", ((0, 2), (5, 3), (12, 1), (15, 2), (22, 3), (28, 2)), ("sulfur", 0)),
    "oil-bearing limestone": seeping("limestone"),
    "oil-bearing limestone_side": seeping("limestone_side"),
    "sandstone_side": strata("sandstone", ((0, 2), (7, 1), (10, 2), (17, 3), (21, 2), (27, 1)), ("sandstone", 0)),
    "komatiite": spinifex,
    "hard ice": ground("hard ice", (5, 12), [("hard ice", 4, 5, 2)], 3),
    "brown ice": ground("brown ice", (3, 8), [("hard ice", 1, 9, 4), ("red sulfur", 0, 7, 3)], 3),
    "serpentinite": ground("serpentinite", (3, 8), [("serpentinite", 4, 9, 4)], 5, ("grey ice", 1)),
    "vent sulfide": ground("vent sulfide", (2, 6), [("acid rich", 3, 13, 3), ("sulfur frost", 2, 9, 3), ("verdigris rich", 2, 6, 2)]),
    "old dark ice": ground("old dark ice", (3, 9), [("grey ice", 0, 9, 3), ("old dark ice", 0, 9, 3)], 2),
    "heavy ice": ground("heavy ice", (4, 9), [("heavy ice", 4, 9, 3), ("hard ice", 3, 5, 2)], 3),
    "shocked iron": ground("shocked iron", (3, 7), [("shocked iron", 4, 12, 4), ("old dark ice", 1, 12, 4)], 2),
    "balloon cloth": weave("cord rich", 6),
    "red balloon cloth": weave("red petal rich", 2),
    "black balloon cloth": weave("chip rich", 2),
    "green balloon cloth": weave("glaze green rich", 3),
    "orange balloon cloth": weave("terracotta rich", 4),
    "plant casing": panel(IRON, 3, 0.03, cross),
    "steam plant wall": panel(IRON, 3, 0.03, pipes),
    "reactor casing": panel(LEAD, 2, 0.0, bolts),
    "reactor wall": panel(LEAD, 2, 0.0, bolts, lambda f: f.stripes(3, 13, 26, 5)),
    "busway": panel(STEEL, 3, 0.01, bars),
}


def texture(name):
    wide = 32 * getattr(TEXTURES[name], "paintings", 1)
    f = Face(wide, 32, random.Random(zlib.crc32(name.encode())))
    TEXTURES[name](f)
    im = Image.new("RGBA", (wide, 32))
    im.putdata([p + (255,) for row in f.px for p in row])
    im.save(ROOT / f"data/textures/{name}.png")
    drafts = ROOT / "data/drafts.txt"
    have, line = drafts.read_text(encoding="utf-8"), f"data/textures/{name}.png\n"
    if line not in have:
        drafts.write_text(have + line, encoding="utf-8", newline="\n")


for n in HOLLOWS:
    MODELS[f"raw {n} mould"] = (f"soft clay hollowed to a {n}", mould(n, True))
    MODELS[f"{n} mould"] = (f"a fired clay slab hollowed to a {n}", mould(n, False))


if __name__ == "__main__":
    for n in sys.argv[1:] or [*MODELS, *TINTS, *TEXTURES]:
        if n in TINTS:
            tint(n)
            continue
        if n in TEXTURES:
            texture(n)
            continue
        k = Kit(n, MODELS[n][0])
        MODELS[n][1](k)
        k.write()
        print(n, len(k.boxes), "boxes")
