"""Carves the things one carries (data/models/*.toml and .png): ore finds, ingots, plates, crushed ores, powders, cans, chips, food, suits and
satellites; and the saplings, which stand in the world as blocks.

    python tools/item-models.py [name ...]      # draws them, adds them to data/drafts.txt; no name: every one below

A thing is carved out of cubes of one pixel (`Carve`): a shape is a function of a place, and the light on its edges and in its creases is painted
from the shape itself. The cubes are then joined into as few boxes as will hold them. Where materials are alike in form, each gets a mark of its
own beside its colour: an ingot its own mould, a powder its own vessel. (Tinder is not here: the developer likes its older look better.) Same names, same pictures: the noise is seeded by the name.
"""
import importlib.util, itertools, math, pathlib, sys, zlib
from PIL import Image

spec = importlib.util.spec_from_file_location("box_models", pathlib.Path(__file__).with_name("box-models.py"))
box = importlib.util.module_from_spec(spec)
spec.loader.exec_module(box)
RAMPS = box.RAMPS
SIDES = {"+x": (1, 0, 0), "-x": (-1, 0, 0), "+y": (0, 1, 0), "-y": (0, -1, 0), "+z": (0, 0, 1), "-z": (0, 0, -1)}


def noise(seed):
    """Smooth noise over a place, -1 to 1: the same for the same seed."""

    def at(x, y, z):
        h = zlib.crc32(b"%d,%d,%d,%d" % (seed, x, y, z))
        return h / 0x7FFFFFFF - 1

    def f(x, y, z):
        a, b, c = math.floor(x), math.floor(y), math.floor(z)
        u, v, w = (t * t * (3 - 2 * t) for t in (x - a, y - b, z - c))
        s = 0.0
        for i, j, k in itertools.product((0, 1), repeat=3):
            s += at(a + i, b + j, c + k) * (u if i else 1 - u) * (v if j else 1 - v) * (w if k else 1 - w)
        return s

    return f


class Carve:
    """Cubes of a pixel, each of a (ramp, shade)."""

    def __init__(self, k):
        self.k, self.rnd, self.cell = k, k.rnd, {}
        # a smooth thing's steps get no bright edge: they would draw rings round it
        self.soft = False
        self.n = noise(k.rnd.randrange(1 << 30))

    def fill(self, lo, hi, what):
        """`what(x, y, z)` at each cube's middle: (ramp, shade), "cut" to take what is there away, or None to leave it."""
        for x, y, z in itertools.product(*(range(math.floor(a), math.ceil(b)) for a, b in zip(lo, hi))):
            m = what(x + 0.5, y + 0.5, z + 0.5)
            if m == "cut":
                self.cell.pop((x, y, z), None)
            elif m:
                self.cell[x, y, z] = m
        return self

    def block(self, at, size, m):
        return self.fill(at, [a + s for a, s in zip(at, size)], m if callable(m) else lambda x, y, z: m)

    def ball(self, at, r, m, rough=0.0, scale=4.0):
        """An egg of the half-widths `r` round `at`, `rough` of its width bumpy."""
        (cx, cy, cz), (rx, ry, rz) = at, r
        reach = 1 + rough

        def f(x, y, z):
            d = math.sqrt(((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 + ((z - cz) / rz) ** 2)
            if d < 1 + rough * self.n(x / scale, y / scale, z / scale):
                return m(x, y, z) if callable(m) else m

        return self.fill((cx - rx * reach, max(0, cy - ry * reach), cz - rz * reach), (cx + rx * reach, cy + ry * reach, cz + rz * reach), f)

    def mirror(self):
        """Front to back: what was carved facing -z faces +z, the side a tall thing's picture is taken from."""
        self.cell = {(x, y, 31 - z): m for (x, y, z), m in self.cell.items()}
        return self

    def drum(self, at, r, h, m):
        """An upright drum from the middle of its foot."""
        cx, cy, cz = at
        return self.fill((cx - r, cy, cz - r), (cx + r, cy + h, cz + r), lambda x, y, z: (m(x, y, z) if callable(m) else m) if math.hypot(x - cx, z - cz) < r else None)

    def grain(self, amount=1.0, scale=2.5):
        """The cubes' shades wander by one, in soft patches."""
        for (x, y, z), (ramp, i) in list(self.cell.items()):
            v = self.n(x / scale + 40, y / scale, z / scale) * amount
            self.cell[x, y, z] = (ramp, i + (v > 0.42) - (v < -0.42))
        return self

    def shade(self, p, side):
        """What a cube shows on one side: lit from above, its upper edges bright, dark at the foot and in a crease."""
        (x, y, z), c = p, self.cell
        ramp, i = c[p]
        if side == "+y":
            walls = sum((x + a, y + 1, z + b) in c for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1)))
            i += 1 - (walls > 0) - (walls > 2)
        elif side == "-y":
            i -= 2
        else:
            a, _, b = SIDES[side]
            i += ((x, y + 1, z) not in c and not self.soft) - ((x + a, y - 1, z + b) in c or y == 0) - (side in ("-x", "-z"))
        r = RAMPS[ramp]
        return r[max(0, min(len(r) - 1, i))]

    def boxes(self):
        """The cubes as boxes: the fewest of six ways to grow them."""
        best = None
        for order in itertools.permutations(range(3)):
            left, out = set(self.cell), []
            for p in sorted(self.cell, key=lambda p: [p[a] for a in reversed(order)]):
                if p not in left:
                    continue
                size = [1, 1, 1]
                for a in order:
                    while size[a] < 60:
                        more = [tuple(p[b] + (size[b] if b == a else d[b]) for b in range(3)) for d in itertools.product(*(range(1 if b == a else size[b]) for b in range(3)))]
                        if not all(q in left for q in more):
                            break
                        size[a] += 1
                left -= {tuple(p[b] + d[b] for b in range(3)) for d in itertools.product(*map(range, size))}
                out.append((p, tuple(size)))
            if best is None or len(out) < len(best):
                best = out
        return best

    def put(self, turn=None, about=None, by=(0, 0, 0)):
        """Hands the carving to the model, all of it turned (degrees about x, y, z) round `about` and moved by `by`."""
        turn = turn if turn and any(turn) else None  # (`Kit.apart` keeps the planes of what is unturned from meeting)
        t = [math.radians(v) for v in turn or (0, 0, 0)]
        for p, (sx, sy, sz) in self.boxes():
            net = Image.new("RGBA", (2 * (sz + sx), sz + sy), (0, 0, 0, 0))
            for (u, v, w, h), side, at in (
                ((sz + sx, sz, sz, sy), "+x", lambda a, b: (sx - 1, sy - 1 - b, sz - 1 - a)),
                ((0, sz, sz, sy), "-x", lambda a, b: (0, sy - 1 - b, a)),
                ((sz, 0, sx, sz), "+y", lambda a, b: (a, sy - 1, b)),
                ((sz + sx, 0, sx, sz), "-y", lambda a, b: (a, 0, sz - 1 - b)),
                ((sz, sz, sx, sy), "+z", lambda a, b: (a, sy - 1 - b, sz - 1)),
                ((2 * sz + sx, sz, sx, sy), "-z", lambda a, b: (sx - 1 - a, sy - 1 - b, 0)),
            ):
                for b in range(h):
                    for a in range(w):
                        q = tuple(i + j for i, j in zip(p, at(a, b)))
                        # (a side against another cube is never seen)
                        if tuple(i + j for i, j in zip(q, SIDES[side])) not in self.cell:
                            net.putpixel((u + a, v + b), self.shade(q, side) + (255,))
            if not net.getbbox():
                continue
            at = [float(v) for v in p]
            if turn:
                half = (sx / 2, sy / 2, sz / 2)
                d = [p[j] + half[j] - about[j] for j in range(3)]
                for a, (i, j) in zip(t, ((1, 2), (2, 0), (0, 1))):
                    d[i], d[j] = d[i] * math.cos(a) - d[j] * math.sin(a), d[i] * math.sin(a) + d[j] * math.cos(a)
                at = [about[j] + d[j] - half[j] for j in range(3)]
            self.k.boxes.append(([a + b for a, b in zip(at, by)], (sx, sy, sz), tuple(turn) if turn else None, net))
            self.k.parts.append(self.k.part)
        return self


# --- What lies loose on the ground, at 32 px a metre: a find is known by its shape before its colour.

STONE = "pebble rich"


def lump(k, at, r, paint, n=3, spin=0.0):
    """A rounded piece of ground stuff on its foot `at` (x, y, z), its half-widths `r`: `n` steps, each a cross of two blocks. Not carved a cube
    at a time: what lies about on the ground is drawn by the thousand, so a find has a dozen or so boxes, not sixty."""
    x, y, z = at
    for j in range(n):
        w = math.sqrt(1 - (j / n) ** 2 * 0.86)
        tall = max(1, round(r[1] * (j + 1) / n))
        for a, b in ((1.0, 0.58), (0.62, 1.0)):
            size = [max(1, round(2 * r[0] * w * a)), tall, max(1, round(2 * r[2] * w * b))]
            c = Carve(k).block([round(x - size[0] / 2), 0, round(z - size[2] / 2)], size, paint)
            c.soft = True
            # (each a hair higher than the last: two tops in one plane flicker, and `Kit.apart` leaves turned boxes alone)
            c.put((0, spin, 0), (x, 0, z), (0, y + 0.017 * (len(k.boxes) % 11), 0))


def mottled(k, ramp, i, *spots):
    """A stuff's painter: `ramp` in soft patches, `spots`: (ramp, shade, how much of it, the size of its patches)."""
    n = noise(k.rnd.randrange(1 << 30))

    def m(x, y, z):
        for j, (what, shade, much, size) in enumerate(spots):
            if n(x / size + 31 * j, y / size, z / size + 17) > 1 - 2 * much:
                return (what, shade)
        v = n(x / 2.4 + 90, y / 2.4, z / 2.4)
        return (ramp, i + (v > 0.35) - (v < -0.35))

    return m


def stones(*lumps, moss=0.0, n=3):
    """Rounded stones, one a (middle, half-widths, turn)."""

    def draw(k):
        plain = mottled(k, STONE, 4)
        green = noise(k.rnd.randrange(1 << 30))
        for (x, z), r, turn in lumps:
            top = max(1, round(r[1])) - 2
            lump(k, (x, 0, z), r, lambda a, b, d: ("fern rich", 2) if moss and b > top and green(a / 3, 9, d / 3) > 1 - 2 * moss else plain(a, b, d), n, turn)

    return draw


def nugget(ramp, stain=None):
    """Native metal: bright knobs run together, a green or dark tarnish in patches."""

    def draw(k):
        m = mottled(k, ramp, 5, (*(stain or (ramp, 2)), 0.3, 2.2))
        for at, r, n in (((14.5, 0, 16.5), (5, 5, 4), 2), ((19.6, 0, 15.4), (3.6, 6, 3.6), 2), ((16, 3, 13.6), (3, 4, 2.6), 2), ((20, 0, 19.4), (2.4, 3, 2), 2)):
            lump(k, at, r, m, n, at[0] * 40 % 90)

    return draw


def tin_find(k):
    """Cassiterite: near black, blunt crystals with bright faces, standing in a piece of pale rock."""
    lump(k, (16, 0, 16), (7.6, 4, 6), mottled(k, "anorthosite", 2), 2, 12)
    for x, z, h, w, turn in ((14, 15.5, 6, 4, (8, 25, 6)), (18.5, 17, 5, 4, (-6, 50, -14)), (17, 13.4, 4, 3, (-10, 10, 4)), (11.4, 17.6, 3, 3, (12, 70, 10))):
        left = round(x - w / 2)
        for up, t in ((h, w), (h + 1, w - 2)):
            o = (w - t) // 2
            c = Carve(k).block((left + o, 2, round(z - w / 2) + o), (t, up, t), lambda a, b, d: ("tin pebble rich", 3 if a < left + w / 2 else 2))
            c.put(turn, (x, 3, z))


def iron_find(k):
    """Kidney ore: a knobbly rust-red lump, a dark metal grey where it broke."""
    m = mottled(k, "iron pebble rich", 4)
    broken = lambda x, y, z: m(x, y, z) if x + 0.4 * z + 0.5 * y > 19.4 else ("steel rich", 2 + ((int(x) + 2 * int(z) + int(y)) % 4 == 0) * 2)
    for at, r, n in (((14, 0, 16), (5, 6, 5), 3), ((19, 0, 18), (4, 5, 4), 2), ((18.4, 0, 12.6), (3.4, 4, 3.2), 2), ((12, 0, 12), (2.6, 3, 2.6), 2)):
        lump(k, at, r, broken, n, 20 * n)


def shells(k):
    """A scallop lying open side down, its ribs spread from the hinge in cream and rose, and half a blue mussel beside it, pearl inside."""
    for a in (-52, -26, 0, 26, 52):
        c, long = Carve(k), 11 - abs(a) // 26
        c.block((14.5, 0, 9), (4, 2, long), lambda x, y, z, a=a: ("flint cortex rich", 6 if int(x) in (15, 16) else 3))
        c.block((15, 2, 11), (2, 1, long - 5), ("flint cortex rich", 7))
        c.put((0, a, 0), (16, 0, 9), (-3, 0.02 * (a + 52) / 26, 1))
    Carve(k).block((11, 0, 8), (5, 2, 3), ("flint cortex rich", 4)).put(None, None, (0, 0.01, 0))
    c = Carve(k).block((21, 0, 15), (5, 2, 9), ("flint rich", 4)).block((22, 0, 24), (3, 2, 2), ("flint rich", 3)).block((22, 2, 16), (3, 1, 7), ("glint rich", 5))
    c.put((0, -24, 0), (23, 0, 19))


def lead_find(k):
    """Galena: bright grey cubes grown through each other, their corners stepped."""
    for x, z, s, y, turn in ((14, 17, 7, 0, (0, 12, 0)), (19.5, 14.5, 6, 0, (0, 40, 0)), (16.5, 14.5, 5, 4, (8, 28, 10)), (20, 19.5, 4, 0, (0, 20, 0)), (11.5, 12.5, 3, 0, (0, 55, 0))):
        c = Carve(k).block((x - s / 2, y, z - s / 2), (s, s, s), ("lead", 3))
        a, b = min(p[0] for p in c.cell), min(p[2] for p in c.cell)
        if s > 4:
            c.fill((a, y + s - 2, b + s - 3), (a + 2, y + s, b + s), lambda *_: "cut")
        for p in c.cell:
            c.cell[p] = ("lead", 3 + (p[1] >= y + s - 1)) if (p[0] - a + p[1]) % 5 else ("galena", 2)
        c.put(turn, (x, y + s / 2, z))


def pitch_find(k):
    """Pitchblende: black grape-like knobs on the yellow and green of its rust."""
    lump(k, (16, 0, 16), (7.4, 2, 6.6), lambda x, y, z: ("acid rich", 5) if (int(x) + int(z)) % 3 else ("fern rich", 5), 1, 10)
    m = mottled(k, "pitchblende pebble rich", 2, ("pitchblende pebble rich", 5, 0.12, 1.2))
    for at, r, n in (((13.2, 1, 17), (3.6, 6, 3.6), 3), ((18.6, 1, 17.4), (3.4, 6, 3.4), 2), ((16, 1, 13), (3.4, 7, 3.4), 3), ((21, 1, 13.6), (2.2, 3, 2.2), 1), ((11, 1, 12.4), (2, 3, 2), 1)):
        lump(k, at, r, m, n, 25 * n)


def chunk(k, at, s, m, vein=None, glint=1):
    """A broken piece about `s` across: two blocks through one middle, turned against each other, so its sides are flat and its corners sharp.
    Each side is of one shade, the light on it. `vein`: another stuff its second block is of."""
    rnd = k.rnd
    x, y, z = at
    turn = [rnd.uniform(-24, 24), rnd.uniform(0, 90), rnd.uniform(-24, 24)]
    for j, (what, part) in enumerate(((m, (1.0, 0.72, 0.8)), (vein or m, (0.74, 0.88, 0.94)))):
        size = [max(2, round(s * v)) for v in part]
        c = Carve(k).block([round(a) for a in (16 - size[0] / 2, 16 - size[1] / 2, 16 - size[2] / 2)], size, what)
        light = {side: rnd.choice((0, 0, 1, 1, -1)) * glint for side in SIDES}
        plain = c.shade
        c.shade = lambda p, side, light=light, plain=plain, c=c: plain(p, side) if light[side] == 0 else RAMPS[c.cell[p][0]][max(0, min(len(RAMPS[c.cell[p][0]]) - 1, c.cell[p][1] + light[side] + (side == "+y")))]
        t = turn if j == 0 else [turn[0] + rnd.uniform(-20, 20), turn[1] + rnd.uniform(28, 56), turn[2] + rnd.uniform(-20, 20)]
        c.put(t, [round(a) + b / 2 for a, b in zip((16 - size[0] / 2, 16 - size[1] / 2, 16 - size[2] / 2), size)], (x - 16, y - 16, z - 16))


def coal(k):
    """Black and sharp, its faces catching the light as glass does."""
    for at, size in (((14, 4.2, 15.4), 10), ((20, 3.2, 18.6), 7), ((19.4, 2.8, 11.6), 6), ((10.4, 2.4, 20.4), 5)):
        chunk(k, at, size, ("coal lump rich", 3), glint=3)


def charcoal(k):
    """Three burnt sticks, their rings still to be seen, grey ash on them, cracked across."""
    for (x, z), long, r, turn, y in (((16, 14.4), 17, 3.1, (0, 24, 0), 0), ((17, 18.4), 13, 2.7, (0, -8, 0), 0), ((15.4, 16.2), 11, 2.3, (0, 62, 0), 5)):
        def f(px, py, pz):
            d = math.hypot(py - y - r, pz - z)
            if d >= r + 0.2 or (int(px) % 5 == 0 and d > r - 1 and py > y + r and (int(px) // 5 + int(pz)) % 2):
                return None
            end = abs(px - x) > long / 2 - 1
            return ("ash", 1 + int(d * 1.3) % 2) if end else ("coal", 3) if (int(pz) + int(py)) % 3 == 0 else ("coal", 1)

        c = Carve(k).fill((x - long / 2, y, z - r - 1), (x + long / 2, y + 2 * r + 1, z + r + 1), f)
        for p in list(c.cell):
            if (p[0], p[1] + 1, p[2]) not in c.cell and c.n(p[0] / 3, 0, p[2] / 2) > 0.45:
                c.cell[p] = ("ash", 3)
        c.put(turn, (x, 0, z))


def coke(k):
    """Dull grey, full of holes as a sponge."""
    for at, r, turn in (((14, 3.6, 16), (6.2, 4.6, 5.6), 15), ((20.8, 2.8, 17.6), (4, 3.6, 3.8), 50), ((19, 2.2, 12.4), (3.4, 2.8, 3), 80)):
        c = Carve(k).ball(at, r, ("ash", 2), 0.22, 2.6).grain(1.4, 2)
        hole = [p for p in c.cell if sum(tuple(a + b for a, b in zip(p, s)) not in c.cell for s in SIDES.values()) == 1 and c.rnd.random() < 0.24]
        for p in hole:
            del c.cell[p]
        for p in hole:
            for s in SIDES.values():
                q = tuple(a + b for a, b in zip(p, s))
                if q in c.cell:
                    c.cell[q] = ("coal", 2)
        c.put((0, turn, 0), (at[0], 0, at[2]))


def flint(k):
    """A nodule of white chalk rind broken open: black glass inside, a flake struck off beside it."""
    lump(k, (13.6, 0, 14.6), (6.4, 7, 5.4), mottled(k, "flint cortex rich", 5, ("flint cortex rich", 3, 0.15, 1.4)), 3, 10)
    for turn, size in ((38, (4, 6, 8)), (52, (5, 5, 6))):
        c = Carve(k).block((16, 0, 13), size, lambda x, y, z: ("flint rich", 4 if (int(z) + 2 * int(y)) % 5 == 0 else 2))
        c.put((0, -turn, 0), (16, 0, 16))
    c = Carve(k)
    for j, w in ((0, 2), (1, 4), (5, 2)):
        c.block((21 - w / 2, 0, 16 + j), (w, 1, 4 if w > 2 else 1), lambda x, y, z: ("flint rich", 5 if int(z) % 2 else 3))
    c.block((20, 1, 17), (1, 1, 4), ("flint rich", 6))
    c.put((0, 28, 0), (21, 0, 19))


# --- Metals.

def ingot(ramp, i, mould, mark=None):
    """A cast bar. `mould`: "bar" (a sloped bar with a shallow well on top), "pig" (two humps: lead), "tee" (a lug at each end: aluminium),
    "billet" (square and sharp, sawn ends: steel), "bloom" (a hammered lump of a bar: iron), "twin" (two thin bars joined: nickel), "cut" (a bar with two notches to break it at: copper), "hip" (a grey stepped block: titanium). `mark`: what is stamped on it, (ramp, shade)."""

    def draw(k):
        c = Carve(k)
        X, Z, L, W, H = 16, 16, 22, 11, 7
        m = (ramp, i)
        if mould in ("bar", "cut", "pig", "tee"):
            for y in range(H):
                s = (y > 2) + (y > 5)
                c.block((X - L / 2 + s, y, Z - W / 2 + s), (L - 2 * s, 1, W - 2 * s), m)
            if mould == "bar":
                c.block((X - L / 2 + 6, H - 1, Z - 1.5), (L - 12, 1, 3), "cut")
            if mould == "cut":
                c.block((X - 5, 4, Z - 6), (2, 3, 12), "cut").block((X + 3, 4, Z - 6), (2, 3, 12), "cut")
            if mould == "pig":
                c.block((X - 2, 4, Z - 6), (4, 3, 12), "cut").block((X - L / 2 - 2, 1, Z - 2), (3, 3, 4), m).block((X + L / 2 - 1, 1, Z - 2), (3, 3, 4), m)
            if mould == "tee":
                c.block((X - L / 2 + 1, 0, Z - 7), (L - 2, 2, 14), "cut").block((X - L / 2 - 1, 3, Z - 4), (4, 4, 8), m).block((X + L / 2 - 3, 3, Z - 4), (4, 4, 8), m)
        elif mould == "billet":
            c.block((X - 12, 0, Z - 4), (24, 7, 8), m)
            for x in (X - 12, X + 11):
                c.block((x, 0, Z - 4), (1, 7, 8), lambda a, b, d: (ramp, i - 1 - (abs(b - 3.5) < 2 and abs(d - Z) < 2.5)))
        elif mould == "bloom":
            c.fill((X - 12, 0, Z - 7), (X + 12, 9, Z + 7), lambda x, y, z: m if abs(x - X) < 10.5 + 1.2 * c.n(1, y / 3, z / 3) and abs(z - Z) < 5.2 + 1.1 * c.n(x / 3, y / 3, 5) and y < 6.6 + 1.6 * c.n(x / 3.5, 3, z / 3.5) else None)
        elif mould == "twin":
            for z in (Z - 5, Z + 1):
                c.block((X - 11, 0, z), (22, 4, 4), m).block((X - 10, 4, z), (20, 1, 4), m)
            c.block((X - 8, 0, Z - 2), (3, 3, 4), m).block((X + 5, 0, Z - 2), (3, 3, 4), m)
        elif mould == "hip":
            c.block((X - 11, 0, Z - 6), (22, 3, 12), m).block((X - 9, 3, Z - 4), (18, 3, 8), m)
        c.grain(1.1 if mould == "bloom" else 0.8, 3)
        if mould == "bloom":
            for p in c.cell:
                if c.n(p[0] / 1.7, p[1] / 1.7 + 30, p[2] / 1.7) > 0.5:
                    c.cell[p] = ("iron pebble rich", 2)
        if mark:
            top = {(x, z): max(y for a, y, b in c.cell if (a, b) == (x, z)) for (x, _, z) in c.cell}
            for x, z in {"bar": [(12 + a, 16) for a in (0, 2, 5, 7)], "billet": [(8 + a, b) for a in range(0, 4) for b in (13, 14, 17, 18)], "tee": [(14 + a, 14 + b) for a, b in ((0, 2), (1, 1), (1, 2), (2, 0), (2, 2), (3, 1), (3, 2), (4, 2))],
                         "twin": [(x, z) for x in (10, 21) for z in (12, 13, 18, 19)], "hip": [(x, 12 + d) for d in range(8) for x in (12, 19)]}[mould]:
                if (x, z) in top:
                    c.cell[x, top[x, z], z] = mark
        c.put()

    return draw


def bismuth(k):
    """Hopper crystals: square stairs that shimmer from gold through rose to blue."""
    glow = [("honey calcite", 3), ("spinel", 3), ("amethyst", 3), ("cold light", 3), ("foxfire", 3), ("honey calcite", 4)]
    for x, z, s, y0, turn in ((14.5, 16.5, 12, 0, 8), (21.5, 14, 7, 0, 30), (12, 11.5, 5, 0, -12)):
        c = Carve(k)
        for y in range(s // 2 + 2):
            a = min(y, s // 2 - 1)
            c.block((x - s / 2 + a / 2, y0 + y, z - s / 2 + a / 2), (s - a, 1, s - a), glow[(y + int(x)) % 6])
        top = s // 2 + 1
        for j in range(1, s // 4 + 1):
            w = s - (s // 2 - 1) - 2 * j
            if w > 0:
                c.block((x - w / 2, y0 + top - j + 1, z - w / 2), (w, 1, w), "cut")
        c.put((0, turn, 0), (x, 0, z))


def plate(ramp, i, kind, mark=None):
    """A sheet of metal, 24 by 18: `kind` is how it is finished."""

    def draw(k):
        c, m = Carve(k), (ramp, i)
        c.block((4, 0, 7), (24, 1, 18), m)
        edge = lambda x, z: min(x - 4, z - 7, 27 - x, 24 - z)
        put = lambda cells, what: [c.cell.__setitem__((x, 0, z), what) for x, z in cells if (x, 0, z) in c.cell]
        every = [(x, z) for x in range(4, 28) for z in range(7, 25)]
        if kind == "beaten":
            # beaten by hand: round dimples, a wavy edge
            c.cell = {p: v for p, v in c.cell.items() if edge(p[0], p[2]) > 0 or c.n(p[0] / 2, 0, p[2] / 2) < 0.15}
            for x, z in every:
                if (x + (z // 4 % 2) * 2) % 4 in (1, 2) and z % 4 in (1, 2):
                    put([(x, z)], (ramp, i - 1 if z % 4 == 1 else i + 1))
        if kind == "rough":
            c.grain(1.6, 2)
            c.cell = {p: v for p, v in c.cell.items() if edge(p[0], p[2]) > 0 or c.n(p[0] / 1.5, 0, p[2] / 1.5) < 0}
            put([(x, z) for x, z in every if edge(x, z) < 2 and c.n(x / 2, 8, z / 2) > 0.1], ("iron pebble rich", 2))
        if kind == "tread":
            # a floor plate's raised bars, every other one the other way
            for x in range(6, 26, 4):
                for z in range(9, 23, 4):
                    way = (x // 4 + z // 4) % 2
                    c.block((x, 1, z), (3, 1, 1) if way else (1, 1, 3), (ramp, i + 1))
        if kind == "soft":
            # so soft that a corner droops over and the sheet sags in folds
            c.block((4, 1, 7), (24, 1, 18), m)
            c.fill((22, 1, 19), (28, 2, 25), lambda x, y, z: "cut" if x + z > 46.5 else None)
            c.fill((20, 2, 17), (27, 3, 24), lambda x, y, z: (ramp, i + 1) if 42.5 < x + z < 46.5 and x < 26 and z < 23 else None)
            c.grain(1.2, 4)
        if kind == "ribbed":
            for x in range(5, 28, 4):
                c.block((x, 1, 7), (2, 1, 18), (ramp, i + 1))
        if kind == "cut":
            # corners taken off, a groove round it, a hole at each corner
            c.cell = {p: v for p, v in c.cell.items() if (min(p[0] - 4, 27 - p[0]) + min(p[2] - 7, 24 - p[2])) > 2}
            put([(x, z) for x, z in every if edge(x, z) == 2], mark)
            put([(x, z) for x in (8, 23) for z in (11, 20)], ("coal", 1))
        if kind == "bossed":
            c.block((6, 1, 9), (20, 1, 14), m).block((8, 1, 11), (16, 1, 10), "cut")
            put([(x, z) for x, z in every if edge(x, z) in (0,)], (ramp, i - 1))
        if kind == "riveted":
            c.block((4, 1, 7), (3, 1, 18), (ramp, i)).block((25, 1, 7), (3, 1, 18), (ramp, i))
            for z in range(8, 25, 4):
                for x in (5, 26):
                    c.block((x, 2, z), (1, 1, 1), (ramp, i + 2))
        if kind == "welded":
            for z in range(7, 25):
                x = 15 + (z % 2)
                c.block((x, 1, z), (1, 1, 1), ("tin rich", 7 if z % 3 else 5))
                put([(14, z), (17, z)], ("copper nugget rich", 3))
                put([(13, z), (18, z)], ("indigo rich", 3))
        if kind in ("tread", "ribbed", "riveted", "welded", "cut"):
            for p, (r, s) in list(c.cell.items()):
                if r == ramp and s == i and c.n(p[0] / 5, p[1], p[2] / 1.2) > 0.4:
                    c.cell[p] = (r, s - 1)
        c.put()

    return draw


# --- Crushed, washed and refined.

def rubble(what, rock=None):
    """A heap of a dozen broken pieces, each with flat sides: `what` the ore's shades, `rock` the stone still on some of them."""

    def draw(k):
        rnd = k.rnd
        spots = [(16, 7, 16, 9)]
        for n, d, y, s in ((5, 5.2, 3.4, 8), (8, 9.4, 1.8, 6)):
            a0 = rnd.random() * 6
            spots += [(16 + math.cos(a0 + 6.283 * j / n) * d, y, 16 + math.sin(a0 + 6.283 * j / n) * d * 0.94, s * rnd.uniform(0.85, 1.15)) for j in range(n)]
        for j, (x, y, z, s) in enumerate(spots):
            m = what[j % len(what)]
            chunk(k, (x, y, z), s, m, rock if j % 3 == 1 else None)

    return draw


def heap(c, m, at, r, h, fleck=None):
    """A smooth cone of something fine: soft ripples, a speck here and there."""
    (cx, cy, cz) = at

    def f(x, y, z):
        d = math.hypot(x - cx, z - cz) / r
        if y - cy < h * (1 - d ** 1.35) + 0.5 * c.n(x / 3, 0, z / 3) and d < 1:
            return fleck if fleck and c.rnd.random() < 0.09 else m

    c.soft = True
    return c.fill((cx - r, cy, cz - r), (cx + r, cy + h + 1, cz + r), f)


def pan(m, fleck):
    """A concentrate in the shallow wooden pan it was washed in: fine, dark and heavy."""

    def draw(k):
        c = Carve(k)
        for y, (r, inner) in enumerate(((8, 0), (9.5, 0), (10.8, 9.4), (11.6, 10.2))):
            c.drum((16, y, 16), r, 1, lambda x, y, z: ("bench wood rich", 3 + (int(x) % 5 == 0) * -1))
            if inner:
                c.drum((16, y, 16), inner, 1, "cut")
        heap(c, m, (16, 2, 16), 9.4, 5, fleck)
        c.grain(0.6, 3).put()

    return draw


def jar(m, label, fleck=None):
    """A powder in a wide glass jar: a cork, a paper label with a mark in its own colour."""

    def draw(k):
        c = Carve(k)
        c.drum((16, 0, 16), 8.4, 1, ("tin rich", 4))
        c.drum((16, 1, 16), 8.4, 8, lambda x, y, z: m if y < 7.5 + c.n(x / 4, 0, z / 4) else ("tin rich", 6))
        c.drum((16, 9, 16), 6.6, 1, ("tin rich", 5)).drum((16, 10, 16), 5.6, 3, ("bench wood rich", 5))
        c.grain(0.7, 3)
        for (x, y, z) in list(c.cell):
            if 1 <= y <= 6 and 11 <= x <= 20 and z >= 20:
                c.cell[x, y, z] = label if 2 <= y <= 5 and 14 <= x <= 17 else ("fat rich", 7)
            elif 1 < y < 8 and x == 11 and z < 16:
                c.cell[x, y, z] = ("glint rich", 7)
            elif fleck and y < 7 and c.rnd.random() < 0.08:
                c.cell[x, y, z] = fleck
        c.put()

    return draw


def sack(m, mark):
    """A white powder in an open paper sack, its rim rolled down, a mark in colour on its front."""

    def draw(k):
        c = Carve(k)
        paper = ("fat rich", 4)

        def body(x, y, z):
            w, d = 8.6 + 0.7 * math.sin(y / 2.4) + (y > 11) * 0.8, 6 + 0.6 * math.sin(y / 2.4 + 1) + (y > 11) * 0.8
            if (abs(x - 16) / w) ** 4 + (abs(z - 16) / d) ** 4 < 1:
                if y > 11 and (abs(x - 16) / (w - 1.8)) ** 4 + (abs(z - 16) / (d - 1.8)) ** 4 < 1:
                    return None
                return (paper[0], paper[1] + (y > 11) - (abs(x - 16) > w - 1.2 and int(y) % 4 == 0))

        c.fill((5, 0, 7), (27, 13, 25), body)
        for x, y, z in list(c.cell):
            if 4 <= y <= 8 and 11 <= x <= 20 and (x, y, z + 1) not in c.cell and z > 16 and (y in (4, 5, 7, 8) or x in (11, 12, 19, 20)):
                c.cell[x, y, z] = mark
        c.grain(0.5, 3)
        heap(c, m, (16, 11, 16), 6.4, 4.4)
        c.put()

    return draw


def drum_of(m, band, steel=("steel rich", 3)):
    """An open steel drum of it, heaped over the rim."""

    def draw(k):
        c = Carve(k).drum((16, 0, 16), 9, 12, steel)
        for y in (0, 5, 11):
            c.drum((16, y, 16), 9.8, 1, (steel[0], steel[1] + 1))
        c.grain(0.8, 3)
        for p in list(c.cell):
            if 7 <= p[1] <= 9:
                c.cell[p] = band if (p[0] + p[1]) // 2 % 2 or band[0] != "yellow petal rich" else ("coal", 1)
        c.drum((16, 10, 16), 8, 2, "cut")
        heap(c, m, (16, 9, 16), 8, 6)
        c.put()

    return draw


def oxides(k):
    """A tray of three heaps: rose, green and yellow, the colours the rare earths' oxides have."""
    c = Carve(k).block((5, 0, 9), (22, 3, 14), ("walnut rich", 4)).block((6, 1, 10), (20, 2, 12), "cut")
    for x, m in ((9.2, ("spinel", 4)), (16, ("olivine", 4)), (22.8, ("honey calcite", 4))):
        heap(c, m, (x, 1, 16), 4.4, 5)
    c.block((12, 1, 10), (1, 2, 12), ("walnut rich", 5)).block((19, 1, 10), (1, 2, 12), ("walnut rich", 5))
    c.grain(0.6, 2).put()


def pellets(ramps, r):
    """Round grains, as bauxite's pisolites and sponge pellets."""

    def draw(k):
        lump(k, (16, 0, 16), (11, 6, 9), mottled(k, ramps[0][0], ramps[0][1] - 1), 2)
        n = 0
        for d, y, m in ((0, 3, 1), (5, 2, 5), (9.4, 0, 7)):
            for j in range(m):
                a = 6.283 * j / m + d
                ramp, i = ramps[n % len(ramps)]
                lump(k, (16 + math.cos(a) * d, y, 16 + math.sin(a) * d), (r, 2 * r + 0.6 * (n % 3), r), lambda *_, ramp=ramp, i=i: (ramp, i), 2, 40 * n % 90)
                n += 1

    return draw


# --- Parts and stuffs.

GOLD = ("gold nugget rich", 5)


def wafer(k):
    """A round slice that shines in all colours, a grid of chips printed on it, a flat cut at its edge."""
    c = Carve(k)
    shine = [("cold light", 2), ("foxfire", 3), ("honey calcite", 3), ("spinel", 3), ("amethyst", 3)]
    for x in range(5, 27):
        for z in range(5, 27):
            d = math.hypot(x - 15.5, z - 15.5)
            if d > 11 or z > 25:
                continue
            band = shine[int((x + z * 0.6) / 4.2 + 0.6 * math.sin(z / 3)) % 5]
            c.cell[x, 0, z] = ("silicon rich", 6) if d > 9.8 or z > 24 else ("silicon rich", 2) if x % 4 == 1 or z % 4 == 1 else band
    c.put()


def boule(k):
    """One long crystal: a round dark mirror of a body, a neck at one end and a cone at the other."""
    def f(x, y, z):
        t = x - 2.5
        r = 1.5 if t < 3 else 1.5 + (t - 3) * 1.4 if t < 6 else 5.7 if t < 22 else 5.7 - (t - 22) * 1.2
        dy, dz = y - 5.5, z - 15.5
        if math.hypot(dy, dz) < r:
            turn = math.degrees(math.atan2(dy, dz))  # up is 90, the front 0
            return ("silicon rich", 7 if 50 < turn < 72 else 5 if 30 < turn < 100 else 4 if turn > 0 else 2)

    c = Carve(k).fill((3, 0, 10), (30, 12, 22), f)
    c.soft = True
    c.put()


def chip(k):
    """A black package with a bright die in its middle and gold legs all round."""
    c = Carve(k).block((8, 1, 8), (16, 3, 16), ("chip rich", 3)).block((12, 4, 12), (8, 1, 8), ("silicon rich", 5))
    for x, z in itertools.product(range(12, 20), range(12, 20)):
        c.cell[x, 4, z] = ("silicon rich", 6) if x in (12, 19) or z in (12, 19) else [("foxfire", 3), ("cold light", 3), ("amethyst", 3), ("honey calcite", 4)][(x // 2 + z // 3) % 4]
    c.cell[9, 3, 9] = ("glint rich", 7)
    for a in range(9, 23, 3):
        for at in ((a, 1, 6), (a, 1, 24), (6, 1, a), (24, 1, a)):
            c.block(at, (1 if at[0] == a and at[2] in (6, 24) else 2, 1, 2 if at[2] in (6, 24) else 1), GOLD)
        for at in ((a, 0, 5), (a, 0, 26), (5, 0, a), (26, 0, a)):
            c.block(at, (1, 1, 1), ("gold nugget rich", 4))
    c.put()


def board(c, x, z, w, d, traces):
    """A green board with gold traces along `traces`: runs of (x, z) steps from a start."""
    c.block((x, 0, z), (w, 1, d), ("board rich", 4))
    for (a, b), steps in traces:
        for dx, dz, n in steps:
            for _ in range(n):
                if (a, 0, b) in c.cell:
                    c.cell[a, 0, b] = GOLD
                a, b = a + dx, b + dz
        if (a, 0, b) in c.cell:
            c.cell[a, 0, b] = ("gold nugget rich", 7)


def circuit_board(k):
    """An empty green board, gold traces from the edge to the places the chips go, a hole in each corner."""
    c = Carve(k)
    board(c, 5, 8, 22, 16, [((8 + 3 * j, 23), [(0, -1, 3 + j % 3 * 2), (1 if j < 3 else -1, -1, 3), (0, -1, 2)]) for j in range(6)] + [((6, 11 + 3 * j), [(1, 0, 4 + j)]) for j in range(3)] + [((25, 10 + 3 * j), [(-1, 0, 3), (-1, 1, 2)]) for j in range(3)])
    for x, z in ((12, 11), (17, 11)):
        for a, b in itertools.product(range(4), range(4)):
            if (a in (0, 3)) != (b in (0, 3)):
                c.cell[x + a, 0, z + b] = GOLD
    for x, z in ((6, 9), (25, 9), (6, 22), (25, 22)):
        del c.cell[x, 0, z]
    c.put()


def control_board(k):
    """The same with its parts on: a black chip, a red and a blue lamp, two silver cans, a row of gold pins."""
    c = Carve(k)
    board(c, 5, 8, 22, 16, [((8 + 3 * j, 23), [(0, -1, 5), (1, 0, 2)]) for j in range(6)] + [((25, 12), [(-1, 0, 6), (0, 1, 3)])])
    c.block((9, 1, 11), (7, 2, 6), ("chip rich", 3)).block((10, 3, 12), (2, 1, 1), ("glint rich", 6))
    for x in (9, 11, 13, 15):
        c.block((x, 1, 10), (1, 1, 1), ("glint rich", 5)).block((x, 1, 17), (1, 1, 1), ("glint rich", 5))
    c.drum((20.5, 1, 11.5), 2, 5, ("tin rich", 5)).drum((24, 1, 15), 1.6, 4, ("blue petal rich", 1))
    c.block((19, 1, 17), (2, 2, 2), ("ember rich", 4)).block((22, 1, 19), (2, 2, 2), ("foxfire", 4))
    for x in range(7, 25, 2):
        c.block((x, 1, 22), (1, 2, 1), GOLD)
    c.put()


def memory(k):
    """A long stick of four black chips, a row of gold contacts along its foot with one gap."""
    c = Carve(k).block((3, 0, 11), (26, 1, 9), ("board rich", 4))
    for j in range(4):
        c.block((4 + 6 * j + (j > 1), 1, 12), (5, 1, 4), ("chip rich", 3)).block((5 + 6 * j + (j > 1), 1, 13), (1, 1, 1), ("glint rich", 6))
    for x in range(3, 29):
        if x != 14:
            c.cell[x, 0, 18] = c.cell[x, 0, 19] = ("board rich", 2) if x % 2 else GOLD
        else:
            del c.cell[x, 0, 18], c.cell[x, 0, 19]
    c.put()


def multimeter(k):
    """A yellow meter: a green window, a round knob with a white mark, a red and a black lead coiled out of its foot."""
    c = Carve(k).block((9, 0, 13), (14, 22, 5), ("yellow petal rich", 4)).block((8, 1, 14), (16, 20, 3), ("coal lump rich", 2))
    c.block((11, 14, 18), (10, 6, 1), ("coal lump rich", 1))
    for x, y in itertools.product(range(12, 20), range(15, 19)):
        c.cell[x, y, 18] = ("fern rich", 7)
    for x, y in ((13, 16), (13, 17), (15, 17), (15, 16), (16, 16), (18, 16), (18, 17), (13, 15), (18, 15), (16, 15)):
        c.cell[x, y, 18] = ("coal lump rich", 1)
    c.fill((11, 4, 18), (21, 13, 20), lambda x, y, z: ("coal lump rich", 3) if math.hypot(x - 16, y - 8.5) < 4 else None)
    c.block((15, 9, 20), (2, 4, 1), ("white petal rich", 7))
    for x, m in ((11, ("red petal rich", 4)), (20, ("coal lump rich", 1))):
        c.block((x, 0, 18), (1, 3, 3), m).block((x, 0, 20), (1, 1, 4), m).block((x if x < 16 else x - 3, 0, 23), (4, 1, 1), m)
    c.put()


def plastic(k):
    """Sheets of shining brown bakelite, one askew on the other, a corner moulded with ribs."""
    for y, turn, i in ((0, 0, 2), (2, 9, 3), (4, -7, 2)):
        c = Carve(k).block((5, y, 8), (22, 2, 16), ("bakelite rich", i))
        for x in range(7, 25):
            for z in range(10, 22):
                if (x - z) % 14 in (0, 1, 4):
                    c.cell[x, y + 1, z] = ("bakelite rich", i + 3)
        c.put((0, turn, 0) if turn else None, (16, 0, 16))


def jerrycan(ramp, i):
    """A pressed steel can with an X in its flank, three bars for a handle and a spout with a clamp."""

    def draw(k):
        c = Carve(k).block((6, 0, 12), (20, 23, 8), (ramp, i))
        for z in (12, 19):
            for x in (6, 25):
                c.block((x, 0, z), (1, 23, 1), "cut")
        c.grain(0.9, 3.5)
        for x, y in itertools.product(range(8, 24), range(3, 20)):
            if abs(abs(x - 15.5) - abs(y - 11) * 0.95) < 1.1:
                c.block((x, y, 20), (1, 1, 1), (ramp, i + 1))
        for z in (12, 15, 18):
            c.block((13, 25, z), (9, 1, 2), (ramp, i)).block((13, 23, z), (2, 2, 2), (ramp, i - 1)).block((20, 23, z), (2, 2, 2), (ramp, i - 1))
        c.block((7, 23, 14), (4, 3, 4), (ramp, i + 1)).block((6, 25, 13), (6, 1, 6), ("tin rich", 5))
        c.put()

    return draw


def oil_can(k):
    """A round can with a long thin spout and a hooped handle, oil at its lip."""
    c = Carve(k)
    c.drum((16, 0, 16), 7.4, 1, ("bronze rich", 3)).drum((16, 1, 16), 7, 8, ("bronze rich", 5))
    for y in range(4):
        c.drum((16, 9 + y, 16), 6 - 1.3 * y, 1, ("bronze rich", 5))
    c.grain(0.8, 3)
    c.fill((9, 3, 9), (23, 6, 23), lambda x, y, z: ("coal lump rich", 2) if 6.2 < math.hypot(x - 16, z - 16) < 7 and z > 16 else None)
    for j in range(12):
        c.block((16 + round(j * 0.85), 13 + j, 15), (2, 1, 2), ("bronze rich", 6 if j > 9 else 4))
    c.block((27, 23, 15), (2, 1, 2), ("honey calcite", 2)).block((28, 21, 15), (1, 2, 1), ("honey calcite", 3))
    for x, y in ((5, 5), (5, 6), (4, 7), (4, 8), (4, 9), (4, 10), (5, 11), (6, 12), (7, 12), (8, 12), (9, 12), (10, 12), (11, 12), (6, 4), (7, 4), (8, 4)):
        c.block((x, y, 15), (2, 1, 2), ("walnut rich", 4))
    c.put()


def flagon(k):
    """Naphtha: a thin yellow spirit in a square glass bottle, a red cap, a flame on its label."""
    c = Carve(k).block((8, 0, 11), (16, 15, 10), ("honey calcite", 4)).block((8, 12, 11), (16, 3, 10), ("tin rich", 6))
    for y in range(3):
        c.block((10 + 1.5 * y, 15 + y, 12 + y), (12 - 3 * y, 1, 8 - 2 * y), ("tin rich", 6))
    c.block((13, 18, 13), (6, 3, 6), ("red petal rich", 4))
    for (x, y, z) in list(c.cell):
        if y < 15 and x in (8, 9) and z == 20 or y < 15 and x == 8 and z in (18, 19):
            c.cell[x, y, z] = ("glint rich", 7)
    flame = ["...#....", "..##....", "..##.#..", ".#####..", ".######.", "..####..", "...##..."]
    for r, row in enumerate(flame):
        for a, ch in enumerate(row):
            c.cell[12 + a, 9 - r, 20] = ("ember rich", 3) if ch == "#" else ("fat rich", 7)
    c.put()


def carboy(k):
    """Sulfuric acid: a round glass jug of amber in a wooden crate, straw round its foot, a stopper wired down."""
    c = Carve(k)
    for y, h in ((0, 2), (4, 2), (8, 2)):
        c.block((6, y, 6), (20, h, 20), ("bench wood rich", 4)).block((8, y, 8), (16, h, 16), "cut")
    for x, z in itertools.product((6, 24), (6, 24)):
        c.block((x, 0, z), (2, 11, 2), ("bench wood rich", 3))
    c.block((8, 0, 8), (16, 1, 16), ("bench wood rich", 2)).block((8, 1, 8), (16, 6, 16), lambda x, y, z: ("straw rich", 4 + int(c.n(x, y, z) * 2.5)))
    c.grain(0.8, 2)
    c.ball((16, 11, 16), (7.4, 7.6, 7.4), lambda x, y, z: ("acid amber", 1) if y < 15 else ("tin rich", 6))
    c.drum((16, 17, 16), 2.8, 3, ("tin rich", 6)).drum((16, 20, 16), 2.4, 2, ("coal lump rich", 2))
    for p in ((11, 14, 20), (11, 13, 21), (12, 15, 20), (12, 14, 21)):
        if p in c.cell:
            c.cell[p] = ("glint rich", 7)
    c.put()


def tar_drum(k):
    """The heavy end of crude: a black drum with no lid, thick and shining inside, run down its side."""
    c = Carve(k).drum((16, 0, 16), 9, 15, ("coal lump rich", 3))
    for y in (0, 7, 14):
        c.drum((16, y, 16), 9.8, 1, ("coal lump rich", 5))
    c.grain(1.0, 3)
    for p in list(c.cell):
        if 9 <= p[1] <= 11:
            c.cell[p] = ("ember rich", 2)
    c.drum((16, 12, 16), 8, 3, "cut").drum((16, 12, 16), 8, 1, ("walnut rich", 2))
    for x, z in ((12, 13), (13, 12), (14, 12), (12, 14)):
        c.cell[x, 12, z] = ("walnut rich", 6)
    for x, low in ((13, 6), (14, 4), (15, 9), (19, 8)):
        z = 16 + math.sqrt(max(0, 9.9**2 - (x - 15.5) ** 2))
        for y in range(low, 15):
            c.block((x, y, int(z)), (1, 1, 1), ("walnut rich", 1 + (y == low)))
    c.put()


def bitumen(k):
    """Cakes of tar from the seep: as black as anything, with the sky in their bent tops."""
    m = lambda x, y, z: ("slate", 3) if (x - 0.7 * z) % 11 < 1.2 and y > 3 else ("slate", 1) if (x - 0.7 * z) % 11 < 2.6 else ("coal", 1)
    lump(k, (15, 0, 15), (9, 7, 7.4), m, 3, 8)
    lump(k, (23.4, 0, 22), (4, 3, 3.4), m, 2, 30)


def bread(k):
    """A round-backed loaf, brown on top and pale at the foot, three slashes in the crust, flour on it."""
    def f(x, y, z):
        if (abs(x - 16) / 12) ** 2.6 + (abs(z - 16) / 7.2) ** 2.6 + (y / 9.2) ** 2.4 < 1:
            return ("autumn", 3)

    c = Carve(k).fill((3, 0, 8), (29, 10, 24), f)
    c.soft = True
    for (x, y, z) in list(c.cell):
        i = 3 + (y < 2) * 2 + (c.n(x / 2.5, y / 2.5, z / 2.5) > 0.35) - (c.n(x / 3, 7, z / 3) > 0.5)
        c.cell[x, y, z] = ("autumn", max(1, min(5, i)))
        if (x, y + 1, z) not in c.cell and y > 4:
            v = (x + (z - 16) * 0.5 - 9) % 7
            if v < 1.6 and 6 < x < 26:
                c.cell[x, y, z] = ("fat rich", 6)
            elif c.rnd.random() < 0.1:
                c.cell[x, y, z] = ("autumn", 5)
    c.put()


def meat(cooked):
    """A cut on the bone: a rim of fat round it, veins through it, and grill marks once it is done."""

    def draw(k):
        lean, i = (("ape fur brown rich", 3) if cooked else ("meat rich", 3))
        rim = ("deer coat rich", 2) if cooked else ("fat rich", 6)
        c = Carve(k)

        def f(x, y, z):
            d = ((x - 15) / 9.5) ** 2 + ((z - 16 - 0.12 * (x - 15)) / (6.8 - 0.14 * (x - 15))) ** 2
            if d < 1 and (y > 0.6 or d < 0.85) and (y < 4.4 or d < 0.82):
                return rim if d > 0.74 else (lean, i)

        c.fill((4, 0, 6), (27, 5, 26), f)
        for (x, y, z), m in list(c.cell.items()):
            if m[0] == lean:
                v = c.n(x / 3.2, 2, z / 1.8)
                if cooked and y > 2 and (x + z) % 5 == 0:
                    c.cell[x, y, z] = ("coal lump rich", 1)
                elif abs(v) < 0.09:
                    c.cell[x, y, z] = rim if not cooked else (lean, 5)
                elif v > 0.45:
                    c.cell[x, y, z] = (lean, i + 1)
        # the bone, and the knob at its end
        c.block((9, 1, 13), (4, 4, 4), ("fat rich", 7)).block((10, 4, 14), (2, 1, 2), ("fat rich", 3))
        c.block((22, 1, 15), (6, 3, 3), ("fat rich", 6)).block((27, 1, 13), (2, 3, 3), ("fat rich", 7)).block((27, 1, 17), (2, 3, 2), ("fat rich", 7))
        c.put()

    return draw


def berries(k):
    """A handful of round red berries, a bright spot on each, two leaves under them."""
    for at, r in (((11.5, 3.6, 19.5), 3.6), ((20.5, 3.6, 19.5), 3.6), ((16.5, 3.4, 11.5), 3.4), ((24.5, 2.6, 13.5), 2.7), ((8.5, 2.6, 12.5), 2.7), ((16.5, 8.6, 16.5), 3.6)):
        c = Carve(k).ball(at, (r, r, r), ("berry rich", 4))
        c.soft = True
        x, y, z = (math.floor(v) for v in at)
        for p in ((x - 1, y + 2, z + 1), (x - 1, y + 2, z), (x, y + 2, z + 1)):
            if p in c.cell:
                c.cell[p] = ("berry rich", 7)
        for p in c.cell:
            if p[1] < y - 1:
                c.cell[p] = ("berry rich", 2)
        top = max(q[1] for q in c.cell)
        c.block((x, top + 1, z), (1, 1, 1), ("fern rich", 2))
        c.put()
    for x, z, turn in ((8, 20, 30), (24, 9, 200)):
        c = Carve(k)
        for j, w in enumerate((1, 3, 5, 5, 3, 1)):
            c.block((x - w / 2, 0, z - 3 + j), (w, 1, 1), ("berry bush rich", 5 if j % 2 else 4))
        c.put((0, turn, 0), (x, 0, z))


def catch(cooked):
    """A fish on its side: a dark back that fades to a silver belly, a round eye, a gill, scales in rows, a forked tail; browned when cooked."""
    rows = [
        "...........####..............",
        ".........########........##..",
        ".....##############....####..",
        "...##################.####...",
        "..#######################....",
        ".#######################.....",
        ".#######################.....",
        "..#######################....",
        "...##################.####...",
        ".....##############....####..",
        ".........#####...........##..",
        "..........###................",
    ]

    def draw(k):
        c = Carve(k)
        for z, row in enumerate(rows):
            for x, ch in enumerate(row):
                if ch != "#":
                    continue
                fin, tail = z in (0, 1, 10, 11), x > 20
                h = 1 if fin else 2 if tail else 2 + round(2.4 * (1 - abs(z - 5.5) / 5.5))
                # (the back's green in three steps to the belly's white)
                m = ("autumn", 2 + (z > 4) + (z > 7)) if cooked else (("fish scale rich", 2 + z) if z < 5 else ("fish scale rich", 7) if z == 5 else ("fish belly rich", min(7, z - 1)))
                if fin or tail:
                    m = ("autumn", 1) if cooked else ("fish fin rich", 5 - (x + z) % 2)
                elif x > 8 and (x + z % 2 * 2) % 4 == 0:
                    m = (m[0], m[1] - 1)
                elif x == 8 - (z in (3, 8)) and 2 < z < 9:
                    m = ("autumn", 0) if cooked else ("fish scale rich", 1)
                if cooked and 9 < x < 20 and (x + z // 3) % 4 == 1 and not fin:
                    m = ("coal lump rich", 1)
                c.block((2 + x, 0, 10 + z), (1, h, 1), m)
        for x, z in itertools.product((5, 6), (13, 14)):
            y = max(q[1] for q in c.cell if q[0] == x and q[2] == z)
            c.cell[x, y, z] = ("fat rich", 7) if cooked else ("glint rich", 7) if (x, z) == (5, 13) else ("coal", 0)
        c.soft = True
        c.put()

    return draw


def pelt(k):
    """A hide laid out: four legs and a neck, thick brown hair, a paler stripe where the back was."""
    def f(x, y, z):
        a, b = abs(x - 16), z - 16
        w = 6.6 + 0.7 * c.n(1, 0, z / 2.5) + max(0, abs(b) - 4) * 0.2
        body = a < w and abs(b) < 8.5
        legs = a < 12.5 and abs(abs(b) - 5 - (a - 5) * 0.45) < 2.3
        neck = a < 2.6 and -12.5 < b < 0 or a < 3.6 and -12.5 < b < -10
        tail = a < 1.2 and 0 < b < 11.5
        if body or legs or neck or tail:
            v = c.n(x / 1.5, 0, z / 3.5)
            return ("ape fur brown rich", 3) if a < 1.4 and b > -9 else ("ape fur brown rich", 5 + (v > 0.3) - (v < -0.3))

    c = Carve(k)
    c.fill((3, 0, 3), (29, 1, 29), f)
    for x, y, z in list(c.cell):
        inside = all((x + a, 0, z + b) in c.cell for a, b in ((1, 0), (-1, 0), (0, 1), (0, -1)))
        if inside:
            c.cell[x, 1, z] = c.cell[x, y, z]
        c.cell[x, 0, z] = ("fat rich", 4)  # the skin's side, seen as a pale rim
    c.put()


def leather(k):
    """Three tanned skins folded over and tied with a cord."""
    for y, turn, i in ((0, 0, 4), (3, 5, 5), (6, -4, 4)):
        c = Carve(k).fill((5, y, 8), (27, y + 3, 24), lambda x, yy, z: ("hide leather rich", i) if (abs(x - 16) / 10.6) ** 6 + (abs(z - 16) / 7.6) ** 6 < 1 else None)
        c.grain(1.2, 4)
        for (x, yy, z) in list(c.cell):
            if yy == y + 1 and z > 16 and (x, yy, z + 1) not in c.cell:
                c.cell[x, yy, z] = ("hide leather rich", 1)
        c.put((0, turn, 0) if turn else None, (16, 0, 16))
    c = Carve(k).block((14.6, 0, 7), (3, 10, 18), ("cord rich", 5)).block((14, 10, 14), (5, 2, 4), ("cord rich", 6)).block((12, 10, 16), (9, 1, 2), ("cord rich", 5))
    c.put()


def coil(k):
    """A wooden reel of bright copper wire, layer on layer, its end hanging loose."""
    def f(x, y, z):
        d = math.hypot(y - 9, z - 16)
        if x < 8 or x >= 24:
            return ("bench wood rich", 4 + (int(d * 1.2) % 3 == 0)) if 2 < d < 9 else None
        if d < 7:
            return ("native copper rich", 5 if int(x) % 2 else 3) if d > 2 else None

    c = Carve(k).fill((6, 0, 7), (26, 18, 25), f)
    c.soft = True
    c.put()
    c = Carve(k).block((22, 1, 22), (1, 5, 1), ("native copper rich", 5)).block((22, 0, 22), (1, 1, 5), ("native copper rich", 5))
    c.put()


def gear(k):
    """A steel wheel cut with teeth all round, a hub, a keyed bore."""
    def f(x, y, z):
        d, a = math.hypot(x - 16, z - 16), math.atan2(z - 16, x - 16)
        r = 11 if math.cos(a * 12) > -0.1 else 8.8
        if d < r and not (d < 2.6 or (abs(z - 16) < 1 and 0 < x - 16 < 3.8)):
            return ("steel", 2 + (d > 8.8)) if d > 7.4 or d < 5 else ("steel", 1)

    c = Carve(k)
    c.fill((4, 0, 4), (28, 4, 28), f)
    c.fill((8, 3, 8), (24, 4, 24), lambda x, y, z: "cut" if 5 < math.hypot(x - 16, z - 16) < 7.4 else None)
    c.fill((10, 4, 10), (22, 6, 22), lambda x, y, z: f(x, y, z) if math.hypot(x - 16, z - 16) < 5 else None)
    c.put()


def bearing(k):
    """Two bright rings with a round of steel balls between them."""
    c = Carve(k).fill((5, 0, 5), (27, 5, 27), lambda x, y, z: ("steel", 3) if 8.6 < math.hypot(x - 16, z - 16) < 11 or 3.4 < math.hypot(x - 16, z - 16) < 5.4 else ("coal", 1) if 5.4 <= math.hypot(x - 16, z - 16) <= 8.6 and y < 2 else None)
    c.soft = True
    c.put()
    for j in range(8):
        a = 6.283 * j / 8 + 0.2
        c = Carve(k).ball((16.5, 3.2, 16.5), (1.7, 1.7, 1.7), ("glint rich", 6))
        c.soft = True
        c.put(None, None, (math.cos(a) * 7 - 0.5, 0, math.sin(a) * 7 - 0.5))


def rivets(k):
    """Three rivets: a round head and a short shank, one of them upright on its head."""
    for x, z, a in ((10, 12, 0), (21, 11, None), (17, 21, 24)):
        c = Carve(k)
        if a is None:  # upright on its head
            c.drum((x, 0, z), 4, 2, ("wrought iron rich", 4)).drum((x, 2, z), 3, 1, ("wrought iron rich", 4)).drum((x, 3, z), 2, 7, ("wrought iron rich", 6))
            c.put()
        else:
            c.drum((x, 0, z), 2, 8, ("wrought iron rich", 5)).drum((x, 8, z), 4, 2, ("wrought iron rich", 6)).drum((x, 10, z), 3, 1, ("wrought iron rich", 7)).drum((x, 11, z), 1.8, 1, ("wrought iron rich", 7))
            c.put((0, a, 90), (x, 4, z))


def crystals_of(m, dust):
    """A heap of loose powder with blunt crystals in it."""

    def draw(k):
        heap(Carve(k), dust, (16, 0, 16), 10, 5).grain(1.2, 2).put()
        for x, y, z, s in ((14.5, 4.4, 15, 7), (20, 2.6, 18, 6), (18.6, 2.4, 11.4, 5), (10.4, 1.8, 19.4, 5), (9.6, 1.4, 11.6, 4)):
            chunk(k, (x, y, z), s, m)

    return draw


def wheat_ears(k):
    """Three golden ears on short stalks that cross, laid down as a fan."""
    cross = (27.5, 15.5)
    for a, lift, pairs in ((33, 0.0, 6), (-31, 0.45, 6), (1, 1.2, 7)):
        cos, sin = math.cos(math.radians(a)), math.sin(math.radians(a))

        def lay(along, side, y, size, turn, m):
            """A block whose middle is `along` the ear from where the stalks cross, and to its `side`."""
            x, z = cross[0] - along * cos + side * sin, cross[1] + along * sin + side * cos
            at = [round(v) for v in (x - size[0] / 2, 0, z - size[2] / 2)]
            by = (x - size[0] / 2 - at[0], y + lift + 0.013 * (len(k.boxes) % 13), z - size[2] / 2 - at[2])
            Carve(k).block(at, size, lambda u, v, w: m(math.floor(u) - at[0])).put((0, a + turn, 0), [at[q] + size[q] / 2 for q in range(3)], by)

        lay(3.5, 0, 1, (17, 1, 1), 0, lambda u: ("straw rich", 4 + (u % 4 > 0)))
        # grains in pairs, each turned out from the stem over the foot of the next, and a row along the top between them
        for n in range(pairs):
            along, last = 13 + 2.7 * n, n >= pairs - 2
            for side in (-1, 1):
                wide = 1.1 if last else 1.6
                lay(along + 0.5 * side, side * wide, 0.4, (4, 2, 2), side * 27, lambda u: ("fallen leaves rich", (6, 5, 4, 2)[u]))
                if n % 2 == (side > 0):
                    # (its beard)
                    lay(along + 3.4, side * (wide + 1.6), 1, (3, 1, 1), side * 20, lambda u: ("straw rich", 5))
            lay(along + 1.2, 0, 1.4, (3, 2, 2), 0, lambda u: ("fallen leaves rich", (6, 5, 3)[u]))
        lay(13 + 2.7 * pairs + 0.6, 0, 0.6, (4, 2, 2), 0, lambda u: ("fallen leaves rich", (6, 6, 5, 3)[u]))
        lay(13 + 2.7 * pairs + 3.4, 0, 1, (3, 1, 1), 0, lambda u: ("straw rich", 6))


# --- The suits, standing up with their faces to +z, each with a shape of its own: a white one with a glass bowl, a red one with filters, a
# shell of rings with a porthole, a lead one with a mantle, a mirror under a sunshade.

def limb(c, x, z, y, h, r, m, rings=None, rz=None):
    """A round length of suit, upright; `rings`: (ramp, shade) of a band every four pixels."""
    rz = rz or r
    c.fill((x - r - 1, y, z - rz - 1), (x + r + 1, y + h, z + rz + 1), lambda a, b, d: (rings if rings and int(b - y) % 4 == 3 else m) if (abs(a - x) / r) ** 3 + (abs(d - z) / rz) ** 3 < 1 else None)


def figure(cloth, dark, boot, glove, rings=None, wide=1.0, arm=3.0, leg=3.6):
    """The body of a suit without its head: boots, legs, a trunk, arms a little out, gloves."""

    def draw(c):
        for m in (-1, 1):
            limb(c, 16 + m * 4.4, 16, 3, 13, leg, cloth, rings)
            c.fill((8, 0, 10), (24, 4, 24), lambda x, y, z, m=m: boot if abs(x - 16 - m * 4.4) < 3.9 - (y > 3) * 0.5 and 12 < z < 21.6 - (y > 2) * 2 else None)
            limb(c, 16 + m * (8.6 * wide + arm - 0.6), 16, 14, 14, arm, cloth, rings)
            limb(c, 16 + m * (8.6 * wide + arm - 0.6), 16.4, 11, 4, arm - 0.4, glove)
        limb(c, 16, 16, 14, 15, 7.8 * wide, cloth, None, 5.4)
        limb(c, 16, 16, 15, 2, 8.2 * wide, dark, None, 5.8)

    return draw


def on_front(c, at, rows, key, off=1):
    """Pixels in letters laid on the front of what is there, `off` proud of it, from the top left of `at` (x, y)."""
    for j, row in enumerate(rows):
        for i, ch in enumerate(row):
            if ch in key:
                x, y = at[0] + i, at[1] - j
                z = max(p[2] for p in c.cell if p[0] == x and p[1] == y)
                c.cell[x, y, z + off] = key[ch]


def tanks(c, m, band, xs=(12.5, 19.5), y=17, h=14):
    for x in xs:
        c.drum((x, y, 8.4), 3, h, lambda a, b, d: band if int(b) in (y + 3, y + h - 4) else m)


def space_suit(k):
    white, grey = ("alumina rich", 5), ("alumina rich", 2)
    c = Carve(k)
    figure(white, grey, ("alumina rich", 3), ("steel rich", 4), None, 0.95)(c)
    tanks(c, ("alumina rich", 4), ("steel rich", 3))
    c.drum((16, 28, 16), 5.4, 2, ("steel rich", 6))
    c.ball((16, 35, 16), (6.8, 6.6, 6.8), lambda x, y, z: ("gold nugget rich", 4) if z > 17.4 and abs(x - 16) < 5.2 and 31.4 < y < 38.6 else ("alumina rich", 6))
    for p in ((13, 37), (14, 37), (13, 36)):
        z = max(q[2] for q in c.cell if q[:2] == p)
        c.cell[(*p, z)] = ("sulfur frost", 4)
    on_front(c, (12, 25), ["gggggggg", "grrgbbgg", "gggggggg", "gwggwggg"], {"g": ("steel rich", 5), "r": ("ember rich", 4), "b": ("blue petal rich", 3), "w": ("glint rich", 7)})
    for m, x in ((("ember rich", 3), 5), (("ember rich", 3), 26)):  # a red band round each arm
        for q in list(c.cell):
            if q[1] in (23, 24) and (q[0] <= 7 or q[0] >= 24):
                c.cell[q] = m
    c.put()


def storm_suit(k):
    cloth, dark = ("terracotta rich", 4), ("leather rich", 3)
    c = Carve(k)
    figure(cloth, dark, dark, dark, None, 1.0, 3.2)(c)
    tanks(c, ("steel rich", 4), ("yellow petal rich", 4), (11.5, 20.5), 16, 17)
    # a hood, and in it a rubber mask: a wide pane of amber and a round filter on each cheek
    c.ball((16, 34, 15.4), (6.8, 7, 6.6), cloth)
    c.drum((16, 27, 16), 7, 2, dark)
    c.fill((11, 29, 18), (21, 39, 24), lambda x, y, z: ("coal lump rich", 3) if abs(x - 16) < 4.8 and z < 23 else None)
    c.fill((12, 34, 22), (20, 38, 24), lambda x, y, z: ("acid amber", 1) if z < 23 else None)
    for m in (-1, 1):
        for y in range(28, 34):
            c.fill((9, y, 20), (23, y + 1, 26), lambda x, yy, z, m=m: (("steel rich", 5 if z < 24.9 else 3)) if math.hypot(x - 16 - m * 4, yy - 31) < 2.6 else None)
    for y in range(17, 28):  # two straps over the chest
        for x in (10, 11, 20, 21):
            zs = [q[2] for q in c.cell if q[0] == x and q[1] == y]
            c.cell[x, y, max(zs)] = dark
    on_front(c, (13, 22), ["dddddd", "dyyyyd", "dddddd"], {"d": ("steel rich", 2), "y": ("yellow petal rich", 5)})
    c.put()


def hard_suit(k):
    shell, ring = ("steel rich", 5), ("steel rich", 2)
    c = Carve(k)
    figure(shell, ring, ("steel rich", 3), ring, ring, 1.1, 3.6, 4)(c)
    c.ball((16, 23, 16), (9.4, 8, 7.4), shell)
    for m in (-1, 1):
        c.ball((16 + m * 11.6, 26, 16), (4.8, 4.4, 4.8), lambda x, y, z: ring if 25 < y < 26 else shell)
        # a claw for a hand
        c.fill((0, 7, 12), (32, 12, 21), lambda x, y, z, m=m: ("bronze rich", 5) if 13 < z < 20 and 1 < abs(x - 16 - m * 12.4) < 2.8 and y < 11.6 else "cut" if abs(x - 16 - m * 12.4) <= 1 and y < 11 else None)
    c.ball((16, 34, 16), (7, 6, 7), shell)
    c.drum((16, 28.6, 16), 7.4, 2, ring)
    # one round port, bolted
    for x, y in itertools.product(range(10, 22), range(28, 41)):
        d = math.hypot(x - 15.5, y - 34)
        if d < 5:
            for z in range(20, 24):
                c.cell[x, y, z] = ("bronze rich", 6 if (x + y) % 3 else 3) if d > 3.4 else ("gold nugget rich", 4)
            if d <= 3.4:
                del c.cell[x, y, 23]
    for p in ((14, 36), (13, 35)):
        c.cell[(*p, 22)] = ("sulfur frost", 4)
    c.put()


def belt_suit(k):
    lead, dark, yellow = ("lead", 3), ("lead", 1), ("yellow petal rich", 5)
    c = Carve(k)
    figure(lead, dark, ("coal lump rich", 3), ("coal lump rich", 3), None, 1.0, 3.2)(c)
    tanks(c, ("lead", 2), yellow)
    # a mantle of lead over the shoulders and an apron to the knees, both edged yellow
    c.fill((2, 22, 6), (30, 30, 26), lambda x, y, z: (yellow if y < 23 else ("lead", 4)) if (abs(x - 16) / (14 - (y - 22) * 0.75)) ** 3 + (abs(z - 16) / (8 - (y - 22) * 0.2)) ** 3 < 1 else None)
    c.fill((10, 8, 20), (22, 22, 23), lambda x, y, z: yellow if y < 9 or abs(x - 16) > 5 else ("lead", 2))
    c.ball((16, 35, 16), (6.4, 6.4, 6.4), lambda x, y, z: ("gold nugget rich", 4) if z > 18 and 33.6 < y < 37.6 and abs(x - 16) < 5 else ("lead", 4))
    # the sign for radiation on the apron
    on_front(c, (12, 20), [".kk..kk.", "kkk..kkk", ".kk..kk.", "...kk...", "...kk...", "..kkkk..", "..kkkk.."], {"k": yellow}, 0)
    c.put()


def mirror_suit(k):
    mirror = lambda x, y, z: ("snow", 2) if (x + y * 1.4) % 13 < 1.4 else ("snow", 0) if (x + y * 1.4) % 13 < 3 else ("steel", 4)
    c = Carve(k)
    figure(("steel", 4), ("steel rich", 3), ("steel rich", 5), ("steel rich", 4), None, 0.95)(c)
    tanks(c, ("steel", 4), ("steel rich", 3))
    for q, m in list(c.cell.items()):
        if m == ("steel", 4):
            c.cell[q] = mirror(*q)
    c.ball((16, 34, 16), (6.2, 6, 6.2), lambda x, y, z: ("mandrill blue rich", 4) if z > 17 and 30.6 < y < 37 and abs(x - 16) < 4.8 else mirror(x, y, z))
    c.drum((16, 27.6, 16), 5.4, 2, ("steel rich", 3))
    # the sunshade over it, gold beneath
    c.fill((4, 39, 4), (28, 42, 28), lambda x, y, z: (("ember rich", 6) if y < 40 else ("snow", 2 if (x + z) % 7 < 2 else 0)) if math.hypot(x - 16, z - 16) < (10.8 if y < 41 else 7.6) else None)
    on_front(c, (13, 24), ["ssssss", "sbbggs", "ssssss"], {"s": ("steel rich", 2), "b": ("blue petal rich", 4), "g": ("foxfire", 4)})
    c.put()


# --- The late ages' metals and parts, and the satellites.

def flight_case(k):
    """A shut case: ribbed bright sides, black corners, two latches and a handle."""
    c = Carve(k)
    c.fill((4, 0, 8), (28, 13, 24), lambda x, y, z: ("steel rich", 2) if 7.6 < y < 8.4 or 7 < y < 8 else ("alumina rich", 4 - (int(x) % 4 == 0)))
    for x, y, z in itertools.product((4, 25), (0, 10), (8, 21)):
        c.block((x, y, z), (3, 3, 3), ("coal lump rich", 3))
    for x in (9, 21):
        c.block((x, 6, 24), (2, 4, 1), GOLD)
    c.block((13, 5, 24), (1, 2, 2), ("coal lump rich", 3)).block((18, 5, 24), (1, 2, 2), ("coal lump rich", 3)).block((13, 6, 25), (6, 1, 1), ("coal lump rich", 4))
    c.soft = True
    c.put()


def bulb(k):
    """A clear bulb on its neck, light down its side, not yet with a lamp's cap."""
    c = Carve(k)
    glass = lambda x, y, z: ("ice", 4) if x < 13.4 and 14 < y < 24 and z > 17 else ("ice", 2 + (y > 20))
    c.ball((16, 17, 16), (7.6, 8, 7.6), glass).drum((16, 6, 16), 3.8, 5, glass).drum((16, 2, 16), 3, 4, glass).drum((16, 1, 16), 3.6, 1, ("ice", 1))
    c.soft = True
    c.put()


def cobalt_chips(k):
    """Broken plates of a blue grey metal."""
    for at, size in (((13, 2.6, 13), 9), ((20, 3, 17), 9), ((13, 3, 20), 8), ((17, 6.4, 16), 8)):
        chunk(k, at, size, ("mandrill blue rich", 6), ("steel", 3), glint=1)


def penetrator(k):
    """Three dark heavy rods with pointed ends, a yellow band round each."""
    for z, y in ((12, 0), (20, 0), (16, 6)):
        c = Carve(k)
        c.fill((2, y, z - 4), (30, y + 8, z + 4), lambda a, b, d, z=z, y=y: (("yellow petal rich", 5) if 7 < a < 10 else ("lead pebble rich", 2)) if math.hypot(b - y - 3.5, d - z) < min(3.6, 1 + (29 - a) * 0.6) and a > 4 else None)
        c.put()


def under_oil(metal, light):
    """A soft metal that air eats, kept under oil in a stoppered jar."""

    def draw(k):
        c = Carve(k)
        c.drum((16, 0, 16), 8.4, 1, ("tin rich", 4)).drum((16, 1, 16), 8.4, 9, lambda x, y, z: ("acid amber", 2 if y > 8 else 1)).drum((16, 10, 16), 8.2, 2, ("tin rich", 6))
        c.drum((16, 12, 16), 6, 3, ("coal lump rich", 3))
        for x, y, z in list(c.cell):
            if 2 <= y <= 6 and abs(x - 15.5) < 5 and z > 16 and c.n(x / 2.2, y / 2.2, 2) > -0.2:
                c.cell[x, y, z] = light if c.n(x / 1.4, y / 1.4, 9) > 0.3 else metal
            elif 1 < y < 11 and x == 10 and z > 16:
                c.cell[x, y, z] = ("glint rich", 7)
        c.soft = True
        c.put()

    return draw


def beads(k):
    """Six heavy bright beads as they come from the arc, in a small dark dish."""
    c = Carve(k)
    c.drum((16, 0, 16), 10, 1, ("coal lump rich", 3)).drum((16, 1, 16), 10.8, 2, ("coal lump rich", 4)).drum((16, 1, 16), 9.6, 2, "cut")
    c.put()
    for j, (x, z, r) in enumerate(((16, 16, 3), (10.5, 14.5, 2.4), (21, 13, 2.6), (13.5, 21, 2.6), (20, 20, 2.4), (15, 10.4, 2.2))):
        Carve(k).ball((x, 1 + r, z), (r + 0.3,) * 3, ("snow", 0 if j % 2 else 1)).put()


def needles(k):
    """A silver metal broken from its still: a crust of long crystals, a yellow tinge where air has been at it."""
    Carve(k).drum((16, 0, 16), 10, 2, ("steel", 2)).put()
    for j in range(11):
        a, d = j * 2.4, 1.5 + (j % 4) * 2
        x, z, h = 16 + math.cos(a) * d, 16 + math.sin(a) * d, 13 - d * 1.1 - j % 3
        c = Carve(k).block((round(x) - 1, 0, round(z) - 1), (3, round(h), 3), lambda x, y, z, h=h: ("straw rich", 6) if y > h - 1 else ("steel", 4))
        c.put((math.sin(a) * d * 6, j * 31, -math.cos(a) * d * 6), (round(x) + 0.5, 0, round(z) + 0.5))


def cathode(k):
    """A thick bright sheet with a knobbly face, hung from a bar by two loops."""
    c = Carve(k)
    c.fill((5, 0, 14), (27, 20, 18), lambda x, y, z: ("pipe copper", 3) if 14.6 < z < 17 or c.n(x / 1.6, y / 1.6, z) > 0.1 and 6 < x < 26 and 1 < y < 19 else None)
    for x in (8, 20):
        c.block((x, 20, 15), (4, 4, 1), ("pipe copper", 4)).block((x, 24, 13), (4, 1, 5), ("pipe copper", 4))
    c.block((2, 22, 15), (28, 2, 2), ("steel rich", 5))
    c.grain(0.9, 2).put()


def moderator(k):
    """Blocks of a reactor's core: six-sided, black and smooth, a hole through each."""
    for x, z, h in ((11, 12, 11), (21, 14, 8), (14, 22, 6)):
        c = Carve(k)
        c.fill((x - 6, 0, z - 6), (x + 6, h, z + 6), lambda a, b, d, x=x, z=z, h=h: (("steel rich", 1) if b > h - 1 else ("coal lump rich", 3)) if max(abs(d - z), abs(a - x) * 0.866 + abs(d - z) * 0.5) < 5 and math.hypot(a - x, d - z) > 1.7 else None)
        c.put()


def comb_tile(k):
    """An ochre tile pierced as a honeycomb, a strip of copper along two sides."""
    c = Carve(k)
    c.fill((5, 0, 5), (27, 5, 27), lambda x, y, z: ("pipe copper", 3) if x < 7 or x > 25 else "cut" if y > 1 and 8 < x < 24 and 7 < z < 25 and int(x - 8) % 4 < 2 and int(z - 7 + 2 * (int(x - 8) // 4 % 2)) % 4 < 2 else ("deer coat rich", 5))
    c.grain(0.8, 2).put()


def dish(k, at, r, turn=None, m=("alumina rich", 6)):
    """A white bowl of radio, open upward before it is turned, its horn in the middle."""
    x, y, z = at
    c = Carve(k)
    c.fill((x - r, y, z - r), (x + r, y + 5, z + r), lambda a, b, d: m if math.hypot(a - x, d - z) < r and int(b - y) - int(math.hypot(a - x, d - z) ** 2 / (r * 2.8)) in (0, 1) else None)
    c.block((round(x - 0.5), y + 1, round(z - 0.5)), (1, 4, 1), ("steel rich", 4)).block((round(x - 0.5), y + 5, round(z - 0.5)), (1, 1, 1), ("ember rich", 4))
    c.put(turn, (x, y, z))


def foil(k, h=12, w=10):
    """The body every satellite has: a box in crumpled gold foil between two grey rims, its engine under it."""
    c = Carve(k)
    c.block((16 - w / 2, 4, 16 - w / 2), (w, h, w), lambda x, y, z: ("steel rich", 5) if y < 5 or y > 3 + h else ("gold nugget rich", 4 + (c.n(x / 1.5, y / 1.5, z / 1.5) > 0.15) - (c.n(x / 1.5, y / 1.5, z / 1.5) < -0.25)))
    c.drum((16, 2, 16), 2, 2, ("steel rich", 3)).drum((16, 0, 16), 3, 2, ("coal lump rich", 3))
    c.put()


def wings(k, long, y=9, deep=8, along="x"):
    """Two wings of sun cells on arms."""
    for m in (-1, 1):
        c = Carve(k)
        a = 16 + m * 5 - (m < 0) * 2
        lo = a + 2 if m > 0 else a - long
        cell = lambda x, yy, z: ("steel rich", 6) if int(x - lo) % 5 == 4 or abs(z - 16) > deep / 2 - 0.6 or abs(z - 16) < 0.6 else ("mandrill blue rich", 4 + (int(x) + int(z)) % 2)
        c.block((a, y, 15), (2, 1, 2), ("steel rich", 5)).block((lo, y, 16 - deep / 2), (long, 1, deep), cell)
        c.put((0, 90, 0) if along == "z" else None, (16, 0, 16))


def satellite(kind):
    def draw(k):
        if kind == "weather":
            # a drum that turns, cells all round it, a white cap with an eye
            c = Carve(k)
            c.drum((16, 2, 16), 8.4, 14, lambda x, y, z: ("steel rich", 6) if y < 3 or y > 15 or int(y) in (6, 11) or int(math.degrees(math.atan2(z - 16, x - 16)) + 180) % 45 < 8 else ("mandrill blue rich", 4))
            c.drum((16, 16, 16), 6, 3, ("alumina rich", 6)).drum((16, 0, 16), 3, 2, ("coal lump rich", 3))
            c.block((13, 7, 22), (6, 5, 3), ("coal lump rich", 2)).block((14, 8, 25), (4, 3, 1), ("ice", 3))
            c.put()
            dish(k, (16, 20, 16), 6, (30, 0, 0))
            return
        foil(k)
        if kind == "relay":
            wings(k, 9, along="z")
            for m in (-1, 1):
                Carve(k).block((16 + (5 if m > 0 else -8), 12, 15), (3, 2, 2), ("steel rich", 5)).put()
                dish(k, (16 + m * 9, 13, 16), 7, (0, 0, m * -62))
            return
        wings(k, {"power": 20, "bus": 6}.get(kind, 11), deep=10 if kind == "power" else 8)
        if kind == "mapping":  # a wide telescope looking ahead
            c = Carve(k)
            c.fill((8, 16, 6), (24, 28, 28), lambda x, y, z: (("ice", 2) if math.hypot(x - 16, y - 21.5) < 3.4 else ("coal lump rich", 2)) if 24 < z < 25 and math.hypot(x - 16, y - 21.5) < 4.4 else (("ember rich", 4) if 20 < z < 22 else ("alumina rich", 6)) if 4.4 <= math.hypot(x - 16, y - 21.5) < 5.6 or z < 9 and math.hypot(x - 16, y - 21.5) < 5.6 else None)
            c.put()
        elif kind == "survey":  # a long boom with a weight at its end, and a fine mast behind
            c = Carve(k)
            for y in range(16, 36):
                for dx, dz in ((0, 0), (2, 0), (0, 2), (2, 2)):
                    c.block((14.5 + dx, y, 14.5 + dz), (1, 1, 1), ("steel rich", 6))
                if y % 4 == 0:
                    c.block((14, y, 14), (3, 1, 3), ("steel rich", 4))
            c.ball((15.5, 38, 15.5), (3.6, 3.6, 3.6), ("ember rich", 4))
            c.put()
        elif kind == "power":  # a copper net that beams it down, held out in front
            c = Carve(k)
            c.block((15, 5, 21), (2, 2, 5), ("steel rich", 5))
            c.fill((8, 0, 26), (24, 14, 28), lambda x, y, z: ("pipe copper", 3) if z < 27 and (int(x) % 3 == 2 or int(y) % 3 == 1 or x < 9 or x > 23) else None)
            c.put()
        else:
            Carve(k).block((14, 16, 14), (4, 1, 4), ("steel rich", 4)).block((15, 17, 15), (1, 6, 1), ("steel rich", 6)).put()

    return draw


# --- Saplings, at 32 px a metre: each a small one of its own tree, in its leaves' and its bark's own colours.

def leafy(c, at, r, ramp, i, bumpy=0.22, thin=0.0, specks=None):
    """A clump of leaves: light on top, dark below, ragged, `thin` of it left out; `specks`: blossom or fruit on its outside."""

    def m(x, y, z):
        v = c.n(x / 1.6, y / 1.6 + 20, z / 1.6)
        return (ramp, i + (y - at[1] > r[1] * 0.3) - (y - at[1] < -r[1] * 0.35) + (v > 0.35) - (v < -0.4))

    leaves = Carve(c.k)
    leaves.n, leaves.soft = c.n, True
    leaves.ball(at, r, m, bumpy, 2.2)
    out = [p for p in leaves.cell if any(tuple(a + b for a, b in zip(p, s)) not in leaves.cell for s in SIDES.values())]
    for p in out:
        v = c.rnd.random()
        if v < thin:
            del leaves.cell[p]
        elif specks and v > 1 - specks[1]:
            leaves.cell[p] = specks[0]
    c.cell.update(leaves.cell)
    c.soft = True


def stem(c, h, bark, i, w=1, lean=0.0, x=16, z=16):
    for y in range(h):
        c.block((round(x - w / 2 + lean * y), y, round(z - w / 2)), (w, 1, w), (bark, i - (y % 4 == 1)))


def tree(crown, leaves, i, bark, j, h, w=1, specks=None, thin=0.1):
    """A stem and the clumps of its crown: (middle, half-widths) each."""

    def draw(k):
        c = Carve(k)
        stem(c, h, bark, j, w)
        for at, r in crown:
            leafy(c, at, r, leaves, i, 0.22, thin, specks)
        c.put()

    return draw


def tiers(leaves, i, bark, j, rows, h):
    """A conifer: skirts of needles one over the other, each drooping at its rim. `rows`: (height, half-width)."""

    def draw(k):
        c = Carve(k)
        stem(c, h, bark, j)
        for y0, r in rows:
            for y in range(4):
                w = r * (1 - y * 0.27)
                c.fill((16 - w - 1, y0 + y, 16 - w - 1), (17 + w, y0 + y + 1, 17 + w), lambda x, yy, z, w=w, y=y: (leaves, i + (y == 3) - (y == 0) + (c.n(x / 1.3, yy, z / 1.3) > 0.4)) if math.hypot(x - 16, z - 16) < w * (1 + 0.24 * math.cos(math.atan2(z - 16, x - 16) * 7 + y0)) + (0.4 if y else -0.2) else None)
        c.block((16, rows[-1][0] + 4, 16), (1, 2, 1), (leaves, i + 1))
        c.soft = True
        c.put()

    return draw


def frond(k, at, a, long, tall, droop, m, w=5, vein=None):
    """One long leaf from `at` toward `a` degrees: three flat lengths, each hanging lower than the last. `m`: (ramp, shade)."""
    x, y, z = at
    slope = tall
    for part in range(3):
        n = max(2, round(long / 3))
        ww = max(1, w - (0, 0, 2)[part]) if w > 2 else w
        net = Image.new("RGBA", (2 * (ww + n), ww), (0, 0, 0, 0))
        r = RAMPS[m[0]]
        for u, v in itertools.product(range(n), range(ww)):
            mid = v == ww // 2
            edge = v in (0, ww - 1) and ww > 2
            if edge and (u + part) % 2 and vein is None or (part == 2 and edge and u == n - 1):
                continue
            c = r[max(0, min(len(r) - 1, m[1] + (part == 1) + mid - (part == 0) - edge * (vein is None)))] if not (mid and vein) else RAMPS[vein[0]][vein[1]]
            net.putpixel((ww + u, v), c + (255,))
        t = math.radians(slope)
        c_, s_, b = math.cos(t), math.sin(t), math.radians(a)
        mx, my, mz = x + math.cos(b) * c_ * n / 2, y + s_ * n / 2, z - math.sin(b) * c_ * n / 2
        k.boxes.append(([mx - n / 2, my, mz - ww / 2], (n, 0, ww), (0.0, float(a), float(slope)), net))
        k.parts.append(k.part)
        x, y, z = x + math.cos(b) * c_ * n, y + s_ * n, z - math.sin(b) * c_ * n
        slope -= droop


def fronds(m, n, h, trunk, long, tall=52, droop=42, w=5, vein=None, shaggy=False):
    """A crown of long leaves on a short trunk: a palm, a date palm, a banana plant."""

    def draw(k):
        c = Carve(k)
        for y in range(h):
            r = 1.9 if shaggy or y < 2 else 1.4
            c.fill((13, y, 13), (19, y + 1, 19), lambda x, yy, z: (trunk[0], trunk[1] + (y % 2) - (shaggy and (int(x + z) + y) % 3 == 0)) if math.hypot(x - 16, z - 16) < r else None)
        c.put()
        for j in range(n):
            frond(k, (16, h - 0.5, 16), 360 * j / n + 13 + k.rnd.uniform(-8, 8), long * k.rnd.uniform(0.88, 1.08), tall + (24 if j % 2 else 0), droop + k.rnd.uniform(-5, 5), (m[0], m[1] + j % 2), w, vein)

    return draw


def leaf_pairs(m, h, bark, long, w, pairs, tall, droop, tip=None):
    """A thin stem with big single leaves up it, two at a time, each pair across the one below. `tip`: the young leaves at the top."""

    def draw(k):
        c = Carve(k)
        stem(c, h, *bark)
        c.put()
        for j in range(pairs):
            for side in (0, 180):
                y = h - 1 - (pairs - 1 - j) * 4
                frond(k, (16.5, y, 16.5), j * 77 + side + 10, long * (1 - 0.13 * j), tall, droop, tip if tip and j == pairs - 1 else (m[0], m[1] + j % 2), w, (m[0], min(7, m[1] + 2)))

    return draw


def canes(k):
    """Five young canes of different height with rings, narrow leaves in pairs near the tips."""
    for x, z, h in ((16, 16, 22), (12, 15, 17), (19, 19, 15), (18, 12, 19), (13, 20, 11)):
        c = Carve(k)
        for y in range(h):
            c.block((x, y, z), (1 if h < 17 else 2, 1, 1 if h < 17 else 2), ("bamboo bark rich", 5 if y % 5 == 4 else 2))
        c.put()
        for j in range(3):
            frond(k, (x + 0.5, h - 1 - 3 * j, z + 0.5), k.rnd.uniform(0, 360), 7, 30, 40, ("bamboo leaves rich", 4 + j % 2), 2)


def weeping(k):
    """A leaning stem and a small crown that hangs in strings almost to the ground."""
    c = Carve(k)
    stem(c, 17, "willow bark rich", 3)
    leafy(c, (16.5, 17, 16.5), (5.4, 3, 5.4), "willow leaves rich", 4, 0.15, 0.1)
    for j in range(15):
        a = j * 2.4
        d = 3 + (j % 3) * 1.5
        x, z, n = round(16 + math.cos(a) * d), round(16 + math.sin(a) * d), 7 + (j * 5) % 7
        for y in range(16 - n, 17):
            if (y + j) % 5:
                c.block((x, y, z), (1, 1, 1), ("willow leaves rich", 3 + (y + j) % 3))
    c.put()


def umbrella(k):
    """A forked stem under a flat wide roof of leaves."""
    c = Carve(k)
    stem(c, 8, "log bark rich", 3)
    for dx, dz in ((1, 0), (-1, 1), (0, -1)):
        for y in range(8, 14):
            c.block((16 + round(dx * (y - 7) * 0.8), y, 16 + round(dz * (y - 7) * 0.8)), (1, 1, 1), ("log bark rich", 3))
    leafy(c, (16.5, 15, 16.5), (9, 2, 8.4), "acacia leaves rich", 4, 0.25, 0.12)
    leafy(c, (14.5, 17, 17.5), (5, 1.6, 4.6), "acacia leaves rich", 5, 0.25, 0.12)
    c.put()


def birch(k):
    """A white stem with black marks, thin clumps of light leaves up both sides."""
    c = Carve(k)
    for y in range(21):
        c.block((16, y, 16), (1, 1, 1), ("birch bark rich", 1 if y % 5 == 2 else 5))
    for at, r in (((18.5, 9, 17), (3, 2.2, 2.6)), ((14, 12.5, 15.5), (3.2, 2.2, 2.8)), ((18.4, 15.6, 15.6), (3, 2.2, 2.8)), ((15.4, 18.6, 17.4), (2.8, 2.2, 2.6)), ((16.5, 22, 16.5), (2, 2.2, 2))):
        leafy(c, at, r, "birch leaves rich", 4, 0.25, 0.25)
    c.put()


def pine(k):
    """A red stem, bare below, with round brushes of long needles at its branches' ends."""
    c = Carve(k)
    stem(c, 18, "pine bark rich", 3)
    for (x, y, z), r in (((21, 10, 17), 3), ((11.5, 12.5, 14.5), 3.2), ((17, 15, 21), 3), ((17.5, 16.5, 11.5), 2.8), ((16.5, 21, 16.5), 3.8)):
        for t in range(6):
            q = t / 6
            c.block((round(16 + (x - 16.5) * q), round(y - 3 + 2 * q), round(16 + (z - 16.5) * q)), (1, 1, 1), ("pine bark rich", 3))
        leafy(c, (x, y, z), (r, r * 0.75, r), "pine leaves rich", 3, 0.3, 0.2)
    c.put()


# --- Fruit, vegetables, and the first clothes.


def leaf(k, at, turn, m=("fern rich", 5), n=6):
    """A pointed leaf lying flat from `at` along +z before it is turned."""
    x, y, z = at
    c = Carve(k)
    for j in range(n):
        w = 1 if j in (0, n - 1) else 3
        c.block((x - (w - 1) / 2, y, z + j), (w, 1, 1), lambda a, b, d: (m[0], m[1] - (int(a) == x)))
    c.put(turn, (x + 0.5, y, z))


def round_fruit(c, at, r, paint, dimple=0.0):
    """A round thing with a hollow where its stalk stands; `paint(x, y, z)` from its middle, each -1 to 1."""
    (cx, cy, cz), (rx, ry) = at, r

    def f(x, y, z):
        a = math.hypot(x - cx, z - cz) / rx
        if a < 1:
            tall = ry * math.sqrt(1 - a * a)
            if cy - tall < y < cy + tall - dimple * math.exp(-((a * rx / 2.4) ** 2)):
                return paint((x - cx) / rx, (y - cy) / ry, (z - cz) / rx)

    c.fill((cx - rx, max(0, cy - ry), cz - rx), (cx + rx, cy + ry, cz + rx), f)
    c.soft = True
    return c


def shine(c, ramp, i, at):
    """A bright spot where the light falls: the outermost cubes nearest to `at`."""
    out = [p for p in c.cell if any(tuple(a + b for a, b in zip(p, s)) not in c.cell for s in SIDES.values())]
    for p in sorted(out, key=lambda p: (sum((a + 0.5 - b) ** 2 for a, b in zip(p, at)), p))[:4]:
        c.cell[p] = (ramp, i)


def apple(k):
    """A red apple, yellow round its stalk and down one side, a leaf on the stalk."""
    c = Carve(k)
    n = c.n
    round_fruit(c, (16, 6.4, 16), (7.4, 6.8), lambda x, y, z: ("yellow petal rich", 4) if y > 0.62 - 0.25 * n(9 * x, 3, 9 * z) and math.hypot(x, z) < 0.5 else ("red petal rich", 5) if n(5 * x, 1.2 * y, 5 * z) > 0.42 else ("red petal rich", 3 if y > -0.5 else 2), 3)
    shine(c, "red petal rich", 7, (11, 11, 11))
    c.put()
    Carve(k).block((15.5, 9, 15.5), (1, 6, 1), ("twig rich", 2)).put((0, 0, -12), (16, 9, 16))
    leaf(k, (16, 13, 16), (-18, 55, 0))


def orange(k):
    """An orange: pores all over, a green star where it hung."""
    c = round_fruit(Carve(k), (16, 7, 16), (7.4, 7.2), lambda x, y, z: ("ember rich", 4 if y > -0.45 else 3), 1.0)
    for p in list(c.cell):
        if (p[0] * 3 + p[1] * 5 + p[2] * 7) % 11 == 0:
            c.cell[p] = ("ember rich", 3)
    shine(c, "ember rich", 7, (11, 12, 11))
    top = max(p[1] for p in c.cell)
    c.block((15, top, 13), (1, 1, 5), ("fern rich", 3)).block((13, top, 15), (5, 1, 1), ("fern rich", 3)).block((15, top + 1, 15), (1, 1, 1), ("twig rich", 3))
    c.put()


def mango(k):
    """A mango on its side, green at one end, gold, and red where the sun was."""
    c = Carve(k)

    def f(x, y):
        v = x + 0.7 * y + 0.25 * c.n(5 * x, 4 * y, 0)
        return ("red petal rich", 4) if v > 0.62 else ("carrot root rich", 5) if v > 0.2 else ("gold nugget rich", 5) if v > -0.62 else ("meadow green rich", 5)

    c.fill((6, 0, 9), (27, 12, 23), lambda x, y, z: f((x - 16) / 9, (y - 5.6) / 5.8) if ((x - 16) / (9.4 if x < 16 else 8.6)) ** 2 + ((y - 5.6 - 0.05 * (x - 16)) / 5.8) ** 2 + ((z - 16) / (6.2 + 0.1 * (x - 16))) ** 2 < 1 else None)
    c.soft = True
    shine(c, "gold nugget rich", 7, (13, 11, 11))
    c.put((0, 20, 0), (16, 0, 16))
    Carve(k).block((23.5, 7, 15.5), (3, 1, 1), ("twig rich", 2)).put((0, 20, 20), (16, 0, 16))


def cherries(k):
    """Two dark cherries on long stalks that meet at a leaf."""
    for x, z, r, lean in ((10.5, 17, 4.3, -24), (21, 15, 4.3, 24)):
        c = round_fruit(Carve(k), (x, 4.2, z), (r, r), lambda a, y, d: ("meat rich", 2 if y > -0.5 else 1), 1.4)
        shine(c, "meat rich", 6, (x - 3, 7, z - 3))
        c.put()
        Carve(k).block((x - 0.5, 7, z - 0.5), (1, 13, 1), ("fern rich", 3)).put((0, 0, lean), (x, 7, z))
    leaf(k, (16, 18, 16), (24, 100, 0), ("fern rich", 5), 8)


def handful(k, places, one):
    """A small heap: `one(c, x, y, z, j)` carves each, then it is turned by its own angles."""
    for j, (x, y, z, turn) in enumerate(places):
        c = Carve(k)
        one(c, x, y, z, j)
        c.soft = True
        c.put(turn, (x, y, z))


HEAP = ((11, 3.5, 19, (0, 10, 0)), (20, 3.5, 20, (0, 40, 0)), (16, 3.5, 11.5, (0, 70, 0)), (24.4, 3.5, 12.6, (0, 25, 0)), (7.6, 3.5, 11.6, (0, 55, 0)), (15.6, 8.4, 16.4, (0, 30, 0)))


def dates(k):
    """Ripe dates on their golden strand, dark and shining, a pale cap on each."""
    for x, z, turn, y in ((8, 11.6, -52, 0), (9.6, 21, 50, 0), (16, 10.6, -50, 0.2), (17.4, 21.6, 52, 0.2), (24, 11.8, -46, 0.1), (25, 20.8, 44, 0.1)):
        c = Carve(k)

        def f(a, b, d):
            u = (a - 16) / 5.6
            if abs(u) ** 2.4 + ((b - 2.8) / 2.9) ** 2 + ((d - 16) / 2.9) ** 2 < 1:
                if a > 20:
                    return ("straw rich", 6)
                return ("bakelite rich", 6 if b > 4.4 and 15 < d < 16.6 and a < 18 else 2 if (int(d) + int(a) // 5) % 3 == 0 else 3)

        c.fill((10, 0, 12), (22, 7, 20), f)
        c.soft = True
        c.put((0, turn, 0), (16, 0, 16), (x - 16, y, z - 16))
    Carve(k).block((3, 1, 15), (28, 2, 2), lambda x, y, z: ("straw rich", 6 if int(x) % 4 else 4)).put(None, None, (0, 0.6, 0))


def raspberries(k):
    """Raspberries: each a cone of small beads, a green collar on top."""

    def one(c, x, y, z, j):
        def f(a, b, d):
            t = (b - y + 4) / 8.5
            if 0 <= t and math.hypot(a - x, d - z) < 4.2 * math.sqrt(max(0, 1 - (1 - min(1, t * 1.25)) ** 2)):
                q = (int(a // 2) + int(b // 2) + int(d // 2)) % 2
                return ("meat rich", (5 if q else 4) - (int(a) + int(b) + int(d)) % 2)

        c.fill((x - 5, y - 4, z - 5), (x + 5, y + 4, z + 5), f)
        c.block((x - 2.5, y + 4, z - 0.5), (5, 1, 1), ("fern rich", 5)).block((x - 0.5, y + 4, z - 2.5), (1, 1, 5), ("fern rich", 5)).block((x - 0.5, y + 5, z - 0.5), (1, 1, 1), ("fern rich", 3))

    handful(k, ((10.5, 4, 19.5, (0, 10, 0)), (21.5, 4, 20, (58, 30, 0)), (16, 4, 11, (-64, 20, 0)), (15.5, 10, 17, (20, 40, 14))), one)


def blueberries(k):
    """Blueberries, pale with bloom, a dark crown on each."""

    def one(c, x, y, z, j):
        c.ball((x, y, z), (3.7, 3.4, 3.7), lambda a, b, d: ("mandrill blue rich", 4 + (b > y + 1.5)))
        top = math.floor(y + 3.4) - 1
        c.fill((x - 2, top, z - 2), (x + 2, top + 1, z + 2), lambda a, b, d: ("mandrill blue rich", 0 if abs(a - x) < 1 and abs(d - z) < 1 else 1 if abs(a - x) < 1 or abs(d - z) < 1 else 6))

    handful(k, [(x, y, z, (-14 if j % 2 else 0, t[1], 10 if j % 3 else 0)) for j, (x, y, z, t) in enumerate(HEAP)], one)


def cranberries(k):
    """Small oval cranberries, glossy and dark, with their little stiff leaves."""

    def one(c, x, y, z, j):
        c.ball((x, y, z), (4.3, 3.2, 3.2), lambda a, b, d: ("berry rich", 1 if a > x + 3 or b < y - 1 else 2 + (c.n(a / 2.5, b / 2.5, d / 2.5) > 0.2)))
        shine(c, "berry rich", 7, (x - 1, y + 3, z - 2))

    handful(k, [(x, y - 0.3, z, t) for x, y, z, t in HEAP], one)
    for x, z, a in ((4, 18, 210), (27, 18, 80), (20, 6, 160)):
        leaf(k, (x, 0, z), (0, a, 0), ("shrub rich", 4), 5)


def strawberries(k):
    """Strawberries: pointed, yellow seeds in rows, a ragged green collar."""

    def one(c, x, y, z, j):
        def f(a, b, d):
            t = (b - y + 5) / 10
            r = 4.7 * min(1, (t * 1.6 + 0.12)) * (1 if t < 0.8 else 0.86)
            if 0 <= t <= 1 and math.hypot(a - x, d - z) < r:
                return ("yellow petal rich", 6) if (int(a) + int(d)) % 3 == 0 and int(b) % 3 == 0 and math.hypot(a - x, d - z) > r - 1.5 else ("red petal rich", 4 if t > 0.25 else 3)

        c.fill((x - 5, y - 5, z - 5), (x + 5, y + 5, z + 5), f)
        c.fill((x - 5, y + 5, z - 5), (x + 5, y + 6, z + 5), lambda a, b, d: ("fern rich", 5) if min(abs(a - x), abs(d - z)) < 1 and max(abs(a - x), abs(d - z)) < 4 else None)
        c.block((x - 0.5, y + 6, z - 0.5), (1, 2, 1), ("fern rich", 4))

    handful(k, ((10.5, 4.6, 18, (78, 24, 0)), (21.5, 4.6, 18.5, (-80, 60, 0)), (16.5, 9.6, 14.5, (64, -50, 0))), one)


def prickly_pears(k):
    """Two fruits of a cactus: barrels with a flat crown, tufts of spines; one cut open, bright inside with black seeds."""

    def one(c, x, y, z, j):
        def f(a, b, d):
            t = (b - y + 7) / 14
            r = 5 * (1 - abs(2 * t - 1.1) ** 2.4 * 0.5)
            if math.hypot(a - x, d - z) < r:
                return ("meat rich", 1) if t > 0.92 and math.hypot(a - x, d - z) < 2.2 else ("spinel", 3 if t > 0.3 else 2)

        c.fill((x - 5, y - 7, z - 5), (x + 5, y + 7, z + 5), f)
        for p in list(c.cell):
            a, b, d = p[0] + 0.5 - x, p[1], p[2] + 0.5 - z
            if math.hypot(a, d) > 3.2 and b % 4 == 1 and (math.floor(math.degrees(math.atan2(d, a)) / 30) + b // 4) % 3 == 0:
                c.cell[p] = ("straw rich", 7)
        if j:
            c.fill((x - 6, y - 7, z - 6), (x + 6, y + 8, z), lambda *_: "cut")
            for p in list(c.cell):
                if p[2] + 0.5 < z + 1 and (e := ((p[0] + 0.5 - x) / 3.9) ** 2 + ((p[1] + 0.5 - y) / 6) ** 2) < 1:
                    c.cell[p] = ("coal", 1) if e < 0.55 and (p[0] * 2 + p[1] * 3) % 7 == 0 else ("spinel", 4 if e < 0.55 else 5)

    handful(k, ((11, 7, 18, (0, 20, 6)), (21.6, 7, 15, (28, 24, 0))), one)


def bananas(k):
    """A hand of three bananas that bend out from one stem: each a bow of short lengths, every one an upright and a flat block."""
    stem = (4.5, 17)
    for j, start in enumerate((62, 34, 6)):
        x, z, way = *stem, start
        for n, (long, r) in enumerate(((3, 1), (4, 2), (4, 3), (4, 3), (4, 3), (4, 2), (2, 1))):
            a = math.radians(way)
            mx, mz = x + math.cos(a) * long / 2, z - math.sin(a) * long / 2
            for wide, tall in ((2 * r, max(1, 2 * r - 2)), (max(1, 2 * r - 2), 2 * r)):
                size = (long + 1, tall, wide)
                at = [16 - long // 2, 0, 16 - wide // 2]
                half = [at[q] + size[q] / 2 for q in range(3)]

                def m(p, y, q, n=n, wide=wide, tall=tall):
                    if n in (0, 6):
                        return ("meadow green rich", 4) if n == 0 else ("bakelite rich", 1)
                    return ("yellow petal rich", 5 if wide < tall else 4 if q < 16 else 3)

                c = Carve(k).block(at, size, m)
                c.soft = True
                c.put((0, way, 0), half, (mx - half[0], 3 - tall / 2 + 0.8 * j + 0.013 * (len(k.boxes) % 11), mz - half[2]))
            x, z, way = x + math.cos(a) * long, z - math.sin(a) * long, way - 17
    Carve(k).block((2, 1, 14), (4, 5, 5), ("meadow green rich", 3)).block((0, 2, 15), (2, 3, 3), ("bakelite rich", 2)).put()


def mother_of_pearl(k):
    """A broken piece of a big shell: its pale bands bend round one corner, the rough dark outside shows along its rim."""
    bands = (("nacre cream", 0), ("pink frost", 1), ("glint rich", 7), ("amethyst", 5), ("nacre rose", 0), ("nacre green", 1), ("glint rich", 7), ("pink frost", 2))

    def f(x, y, z):
        r, a = math.hypot(x - 4, z - 27), math.degrees(math.atan2(27 - z, x - 4))
        edge = 25 - 1.5 * (int(a / 11) % 2) - 4 * (56 < a < 67)
        if 4 < a < 88 and 3 < r < edge:
            up = 0 if r < 11 else 1 if r < 18 else 2 if r < 22 else 3
            if up <= y < up + 2:
                return ("bakelite rich", 1) if r > edge - 1.7 or y < up + 1 else bands[int(r / 2.7) % 8]

    c = Carve(k).fill((3, 0, 1), (32, 6, 28), f)
    c.soft = True
    c.put()


def life_support(k):
    """A white rack, its front open to +z: an oxygen bottle with a green band, a fan behind its guard, a loop of blue water, a lamp."""
    c = Carve(k).block((7, 0, 10), (18, 25, 11), ("alumina rich", 6))
    c.block((7, 0, 10), (18, 2, 11), ("steel rich", 2)).block((7, 23, 10), (18, 2, 11), ("steel rich", 3))
    c.fill((9, 3, 17), (23, 22, 21), lambda x, y, z: "cut").fill((9, 3, 16), (23, 22, 17), lambda x, y, z: ("steel rich", 1))
    c.fill((9, 3, 16), (15, 21, 21), lambda x, y, z: (("meadow green rich", 5) if 14 < y < 17 else ("alumina rich", 5) if y < 19 else ("bronze rich", 5)) if math.hypot(x - 12, z - 18.5) < (2.7 if y < 18 else 2.1 if y < 19 else 1.1) else None)

    def fan(x, y, z):
        r, a = math.hypot(x - 19, y - 17.5), math.atan2(y - 17.5, x - 19)
        return None if r > 4.1 else ("alumina rich", 5) if r > 3.1 else ("bronze rich", 5) if r < 0.9 else ("steel rich", 6 if math.sin(a * 4 + r) > 0 else 2)

    c.fill((15, 13, 18), (24, 22, 20), fan)
    c.fill((15, 3, 17), (23, 12, 19), lambda x, y, z: ("blue petal rich", 6 if z > 18 else 4) if int(y) in (4, 7, 10) or (int(y) in (5, 6) and x > 22) or (int(y) in (8, 9) and x < 16) else None)
    c.block((22, 23, 21), (1, 1, 1), ("meadow green rich", 7)).block((20, 23, 21), (1, 1, 1), ("ember rich", 5))
    c.put()


def potato(k):
    """Two knobbly brown potatoes, their eyes in dark dimples, earth on them."""
    for at, r, turn in (((15, 5, 17.4), (9, 5.2, 6), 18), ((22, 3.4, 9), (5, 3.6, 4), -30)):
        c = Carve(k).ball(at, r, ("potato skin rich", 5), 0.13, 4.5)
        c.soft = True
        c.grain(1.3, 2.2)
        skin = sorted(p for p in c.cell if sum(tuple(a + b for a, b in zip(p, s)) not in c.cell for s in SIDES.values()) == 1 and p[1] > 1)
        for p in k.rnd.sample(skin, 9 if r[0] > 6 else 4):
            for s in ((0, 0, 0), (1, 0, 0)):
                q = tuple(a + b for a, b in zip(p, s))
                if q in c.cell:
                    c.cell[q] = ("potato skin rich", 1 if not any(s) else 3)
        c.put((0, turn, 0), (at[0], 0, at[2]))


def turnip(k):
    """A round white root, purple over its shoulders, a thin tail, its leaves cut short."""
    c = Carve(k)
    n = c.n
    round_fruit(c, (16, 9.4, 16), (7.6, 6.4), lambda x, y, z: ("amethyst", 2 + (n(6 * x, 2 * y, 6 * z) > 0.3)) if y > 0.12 + 0.22 * n(5 * x, 0, 5 * z) else ("fat rich", 7 if y > -0.6 else 5), 1.4)
    c.fill((13, 0, 13), (19, 5, 19), lambda x, y, z: ("fat rich", 4) if math.hypot(x - 16, z - 16) < 0.5 + y * 0.5 else None)
    c.put()
    for a in (10, 80, 150, 225, 300):
        tall = 7 + a % 4
        s, t = 16 + math.sin(math.radians(a)), 16 + math.cos(math.radians(a))
        Carve(k).block((s - 0.5, 14, t - 0.5), (1, tall, 1), ("reed spring rich", 6)).block((s - 1.5, 14 + tall - 4, t - 0.5), (3, 4, 1), ("fern rich", 5)).put((16, a, 0), (s, 14, t))


def pumpkin(k):
    """A squat orange pumpkin in ribs, its stalk bent."""

    def f(x, y, z):
        a, d = math.atan2(z - 16, x - 16), math.hypot(x - 16, z - 16)
        rib = abs(math.cos(a * 4.5))
        r = 9.6 * (0.86 + 0.14 * rib)
        if d < r:
            tall = 6.6 * (1 - (d / r) ** 2.6) ** 0.5
            if 7 - tall < y < 7 + tall - 2.6 * math.exp(-((d / 3) ** 2)):
                return ("carrot root rich", (2 if rib < 0.35 else 4 if rib < 0.85 else 5) - (y < 3))

    c = Carve(k).fill((6, 0, 6), (26, 14, 26), f)
    c.soft = True
    c.put()
    Carve(k).block((15, 10, 15), (2, 5, 2), ("shrub rich", 3)).block((14.5, 10, 14.5), (3, 2, 3), ("shrub rich", 4)).put((0, 20, -16), (16, 10, 16))


def corn(k):
    """A cob, its kernels in rows, the husk pulled back from it."""

    def f(x, y, z):
        r = 3.9 * min(1, 1.15 * math.sqrt(max(0, (27.5 - x) / 9))) if x > 18 else 3.9
        if math.hypot(y - 4.4, z - 16) < r:
            return ("yellow petal rich", 3 if int(x) % 2 and (int(y) + int(z)) % 2 else 5 if (int(x) // 2 + int(z)) % 4 else 6)

    c = Carve(k).fill((8, 0, 12), (28, 9, 20), f)
    c.soft = True
    c.put()
    Carve(k).block((3, 3, 15), (4, 3, 3), ("reed spring rich", 6)).put()
    for y, z, tilt, a in ((1, 16, 4, 14), (4, 12, 6, 26), (4, 20, 6, -26), (8, 16, 20, 0)):
        c = Carve(k)
        for j, w in enumerate((3, 5, 5, 6, 6, 5, 4, 3, 1)):
            c.block((5 + 1.5 * j, y, z - w / 2), (2, 1, w), lambda x, b, d: ("meadow green rich", 6 if int(d) % 2 else 5))
        c.put((0, a, tilt), (5, y, z))


def weave(x, y, z):
    """Plaited grass: strands over and under each other."""
    u = int(x) + int(z)
    return ("cord rich", (6 if (u // 2 + int(y) // 2) % 2 else 5) - (int(y) % 2 == 0 and u % 2 == 0))


def hide_of(k):
    """Brown hide in soft patches."""
    n = noise(k.rnd.randrange(1 << 30))
    return lambda x, y, z: ("hide leather rich", 4 + (n(x / 3, y / 3, z / 3) > 0.25) - (n(x / 2 + 50, y / 2, z / 2) > 0.45))


def cloth(k, stuff):
    """What a piece is made of, its edges and its seams."""
    return (weave, ("cord rich", 3), ("cord rich", 7)) if stuff == "fibre" else (hide_of(k), ("hide leather rich", 2), ("fat rich", 6))


def cap(stuff):
    """A round crown on a brim (fibre) or with flaps over the ears (leather)."""

    def draw(k):
        m, edge, seam = cloth(k, stuff)
        c = Carve(k)
        c.fill((8, 1, 8), (24, 11, 24), lambda x, y, z: m(x, y, z) if ((x - 16) / 7.4) ** 2 + ((z - 16) / 7.4) ** 2 + ((y - 1) / 9) ** 2 < 1 else None)
        c.soft = True
        if stuff == "fibre":
            c.fill((4, 1, 4), (28, 2, 28), lambda x, y, z: (edge if math.hypot(x - 16, z - 16) > 10.4 else m(x, y, z)) if math.hypot(x - 16, z - 16) < 11.4 else None)
            c.fill((8, 2, 8), (24, 4, 24), lambda x, y, z: ("leather rich", 4) if 6.2 < math.hypot(x - 16, z - 16) < 7.9 else None)
        else:
            for p in list(c.cell):
                if p[0] in (15, 16) and p[1] > 2:
                    c.cell[p] = seam if (p[1] + p[2]) % 3 == 0 else edge
            c.fill((8, 1, 8), (24, 3, 24), lambda x, y, z: ("fat rich", 5 + (c.n(x, y, z) > 0)) if 6.4 < math.hypot(x - 16, z - 16) < 8.2 else None)
        c.put(None, None, (0, 0 if stuff == "fibre" else 9, 0))
        if stuff != "fibre":
            for s in (-1, 1):
                Carve(k).block((16 + s * 8.5 - 1, -4, 13), (2, 6, 6), m).block((16 + s * 8.5 - 1, -5, 14), (2, 1, 4), edge).block((16 + s * 8.5 - 0.5, -9, 15.5), (1, 4, 1), seam).put(None, None, (0, 9, 0))

    return draw


def top(stuff):
    """A shirt with short sleeves held out and an open neck; the leather one laced in front, pads on its shoulders."""

    def draw(k):
        m, edge, seam = cloth(k, stuff)

        def trunk(x, y, z):
            half = 6 + 0.06 * abs(y - 9) + (0.7 if y < 2 else 0)
            if (abs(x - 16) / half) ** 4 + (abs(z - 16) / 3.6) ** 2.6 < 1 and not (y > 21 and (abs(x - 16) / 3.4) ** 2 + ((z - 15) / 3) ** 2 < 1 + (y - 22) * 0.2):
                return edge if y < 1 or (y > 20 and (abs(x - 16) / 4.4) ** 2 + ((z - 15) / 4) ** 2 < 1) else m(x, y, z)

        c = Carve(k).fill((7, 0, 11), (25, 24, 21), trunk)
        # (dark inside the neck)
        c.fill((13, 20, 13), (19, 21, 17), lambda x, y, z: ("leather rich", 1))
        if stuff == "fibre":
            c.fill((8, 7, 11), (24, 9, 21), lambda x, y, z: ("leather rich", 4) if (int(x), int(y), int(z)) in c.cell else None)
        front = {}
        for (x, y, z) in c.cell:
            front[x, y] = min(z, front.get((x, y), 99))
        for (x, y), z in front.items():
            if stuff == "leather" and x in (14, 15, 16, 17) and 3 < y < 20:
                c.cell[x, y, z] = seam if (x - 14 == y % 4 or 17 - x == y % 4) else edge
            elif stuff == "fibre" and x in (15, 16) and 13 < y < 20:
                c.cell[x, y, z] = edge
        if stuff == "fibre":
            c.block((16, 3, 11), (1, 5, 1), ("leather rich", 5)).block((14, 4, 11), (1, 4, 1), ("leather rich", 5))
        c.mirror().put()
        for s in (-1, 1):
            x = 16 + s * 7
            c = Carve(k).fill((x - 3, 10, 12.5), (x + 3, 23, 19.5), lambda a, y, z: (edge if y < 11 else m(a, y, z)) if (abs(a - x) / 2.8) ** 2.6 + (abs(z - 16) / 3.3) ** 2.6 < 1 else None)
            if stuff == "leather":
                c.fill((x - 4, 20, 12), (x + 4, 24, 20), lambda a, y, z: (seam if y < 21 and int(z) % 2 else ("hide leather rich", 5)) if (abs(a - x) / 3.7) ** 2.4 + (abs(z - 16) / 4) ** 2.4 + ((y - 20) / 4) ** 2 < 1 else None)
            c.mirror().put((0, 0, s * 9), (x, 22, 16))

    return draw


def trousers(stuff):
    """Two legs a little apart under a belt; patches on the leather one's knees."""

    def draw(k):
        m, edge, seam = cloth(k, stuff)
        c = Carve(k).fill((8, 13, 11), (24, 20, 21), lambda x, y, z: (("leather rich", 3) if 17 < y < 19 else m(x, y, z)) if (abs(x - 16) / 7) ** 4 + (abs(z - 16) / 3.9) ** 2.6 < 1 and not (y > 19 and (abs(x - 16) / 5.4) ** 4 + (abs(z - 16) / 2.6) ** 2.6 < 1) else None)
        c.fill((11, 18, 13), (21, 19, 19), lambda x, y, z: ("leather rich", 1) if (abs(x - 16) / 5.4) ** 4 + (abs(z - 16) / 2.6) ** 2.6 < 1 else None)
        c.block((14.5, 17, 11.5), (3, 2, 1), ("bronze rich", 6) if stuff == "leather" else ("cord rich", 7))
        c.mirror().put()
        for s in (-1, 1):
            x = 16 + s * 3.6

            def f(a, y, z):
                if (abs(a - x) / 3.3) ** 2.6 + (abs(z - 16) / 3.6) ** 2.6 < 1:
                    if stuff == "leather" and z < 14 and 5 < y < 10 and abs(a - x) < 2.4:
                        return seam if y in (5.5, 9.5) and int(a) % 2 else ("hide leather rich", 6)
                    if stuff == "leather" and s * (a - x) > 2.2 and int(z) == 15:
                        return seam if int(y) % 2 else edge
                    return edge if y < 1 else m(a, y, z)

            Carve(k).fill((x - 4, 0, 12), (x + 4, 14, 20), f).mirror().put((0, 0, s * 5), (x, 14, 16))

    return draw


def boots(stuff):
    """A pair: round toes to +z, a sole, cords wound up the shaft."""

    def draw(k):
        m, edge, seam = cloth(k, stuff)
        for x, turn in ((9.6, -10), (22.4, 10)):
            def f(a, y, z):
                foot = (abs(a - x) / 3.7) ** 2.6 + (abs(z - 13.5) / 7.4) ** 2.8
                shaft = (abs(a - x) / 3.4) ** 2.6 + (abs(z - 17.4) / 3.4) ** 2.6
                if y < 1:
                    return ("leather rich", 1) if foot < 1.12 else None
                if y < 5 and foot + (max(0, y - 2) / 5) ** 2 * (1 if z < 13 else 0) < 1:
                    return m(a, y, z)
                if 4 <= y < 13 and shaft < 1:
                    if y > 11 and (abs(a - x) / 2.1) ** 2.6 + (abs(z - 17.4) / 2.1) ** 2.6 < 1:
                        return ("leather rich", 0) if y < 12 else None
                    if y > 11:
                        return ("fat rich", 5 + int(a + z) % 2) if stuff == "leather" else edge
                    return seam if stuff == "leather" and z < 15 and (int(a) + int(y)) % 2 and abs(a - x) < 1.6 else ("leather rich", 4) if stuff == "fibre" and int(y) % 4 == 2 else m(a, y, z)

            Carve(k).fill((x - 5, 0, 5), (x + 5, 14, 22), f).mirror().put((0, turn, 0), (x, 0, 16))

    return draw


PLATES = {"copper": ("iron pebble rich", 5, ("iron pebble rich", 7)), "iron": ("wrought iron rich", 5, ("wrought iron rich", 7)),
          "steel": ("steel rich", 5, ("bronze rich", 5)), "composite": ("coal lump rich", 4, ("acid rich", 5))}


def sabatons(metal):
    """A pair of plate boots: lames over the toes, a greave round an open shaft, a strap with a buckle, a leather sole and lining."""
    ramp, i, edge = PLATES[metal]

    def draw(k):
        for x, turn in ((9.4, -9), (22.6, 9)):
            c = Carve(k)

            def f(a, y, z):
                # (carved with the toes to -z; each lame steps up over the one before it)
                lame = int(z - 5) // 3
                foot = (abs(a - x) / 4.2) ** 3 + (abs(z - 13.5) / 8.2) ** 3.2
                shaft, hole = ((abs(a - x) / r) ** 3 + (abs(z - 17.6) / r) ** 3 for r in (4.4, 3.3))
                if y < 1:
                    return ("leather rich", 1) if foot < 1.2 else None
                if y >= 7 and shaft < 1:
                    if hole < 1:
                        return ("leather rich", 0) if y < 11 else None
                    if y > 14:
                        return edge
                    return ("leather rich", 3) if 8 <= y < 10 else (ramp, i + (abs(a - x) < 1) - (int(y) == 12))
                if y < 7 and foot < 1 and y < 3.2 + lame:
                    return (ramp, i + 1 - (int(z - 5) % 3 == 2) * 3) if z < 14 else (ramp, i)

            c.fill((x - 5, 0, 4), (x + 5, 16, 23), f)
            c.soft = True
            out = 1 if turn > 0 else -1
            c.block((math.floor(x + out * 4) - (out < 0), 8, 16), (1, 2, 3), ("gold nugget rich", 6))
            c.mirror().put((0, turn, 0), (x, 0, 16))

    return draw


def solder(k):
    """A narrow wooden reel of thick bright wire, its end bent out to be used."""

    def f(x, y, z):
        d = math.hypot(y - 10, z - 16)
        if x < 12 or x >= 20:
            return ("bench wood rich", 5 if 8.6 < d else 3 + int(x) % 2) if 2.2 < d < 10 else None
        if d < 8:
            return ("tin rich", 7 if int(x) % 2 else 4) if d > 2.2 else None

    c = Carve(k).fill((10, 0, 6), (22, 20, 26), f)
    c.soft = True
    c.put()
    c = Carve(k).block((15, 0, 23), (2, 2, 7), ("tin rich", 6)).block((17, 0, 28), (6, 2, 2), ("tin rich", 6)).block((21, 0, 24), (2, 2, 4), ("tin rich", 7))
    c.put()


def twist_drill(k):
    """A drill bit laid down: a round shank, two flutes wound along it, a point."""

    def f(x, y, z):
        r, u, v = math.hypot(y - 4, z - 16), y - 4, z - 16
        if x < 10:
            return ("wrought iron rich", 4 + (int(x) == 9)) if r < 2.9 else None
        long = 4.2 * min(1.0, (31.5 - x) / 4)
        if r >= long:
            return None
        # (how far round from the flute's middle, of a half turn)
        round_ = abs(((math.atan2(v, u) - x * 0.42) / math.pi) % 1 - 0.5)
        if round_ > 0.27:
            return ("steel rich", 2) if r < 2.6 else None
        return ("steel rich", 7 if round_ > 0.17 else 5)

    c = Carve(k).fill((1, 0, 11), (32, 9, 21), f)
    c.soft = True
    c.put()


# --- Mushrooms and what grows wild: drawn in number on the ground, so each is some twenty blocks and not carved a cube at a time.


def tiers_of(k, x, z, layers, spin=0.0):
    """Round flat pieces on one another: (height of its foot, its own height, half-width, painter from the middle)."""
    for y, h, r, m in layers:
        for a, b in ((2 * r, round(1.24 * r)), (round(1.24 * r), 2 * r)) if r >= 2 else ((2 * r, 2 * r),):
            a, b = round(a), round(b)
            # (its own middle: half a pixel off the grid when it is an odd number wide)
            mx, mz = 16 - a // 2 + a / 2, 16 - b // 2 + b / 2
            c = Carve(k).block((16 - a // 2, y, 16 - b // 2), (a, h, b), lambda p, q, t, m=m, mx=mx, mz=mz: m(p - mx, q, t - mz) if callable(m) else m)
            c.soft = True
            # (each a hair higher than the last: two tops in one plane flicker)
            c.put((0, spin, 0), (mx, 0, mz), (x - mx, 0.017 * (len(k.boxes) % 11), z - mz))


def toadstool(k):
    """The red one with white warts: a ring on its stem, pale gills, a young one still a ball beside it."""
    warts = noise(k.rnd.randrange(1 << 30))
    red = lambda i: lambda x, y, z: ("white petal rich", 7) if warts(x / 1.1, y, z / 1.1) > 0.3 else ("mushroom cap rich", i)
    pale = ("mushroom stem rich", 6)
    tiers_of(k, 14, 15, ((0, 2, 2.5, ("mushroom stem rich", 5)), (2, 6, 1.5, pale), (5, 1, 3, ("mushroom stem rich", 7)), (7, 1, 5, ("mushroom stem rich", 4)), (8, 2, 6.5, red(3)), (10, 1, 5, red(4)), (11, 1, 3, red(5))), 12)
    tiers_of(k, 23, 21, ((0, 3, 1, pale), (3, 2, 2.5, red(3)), (5, 1, 1.5, red(4))), 40)


def chanterelle(k):
    """Golden funnels, hollow, wavy at the rim, ribs running down the stem."""
    gold = lambda i: lambda x, y, z: ("gold nugget rich", i - (int(math.degrees(math.atan2(z, x)) // 30) % 2))
    for x, z, h, r, spin in ((12, 14, 3, 4.5, 10), (21, 18, 2, 4, 50), (14, 22, 1, 3, 30)):
        tiers_of(k, x, z, ((0, h, 1, ("gold nugget rich", 3)), (h, 2, 2, gold(4)), (h + 2, 1, r - 1, gold(4)), (h + 3, 1, r, lambda a, y, b, r=r: ("ember rich", 4) if math.hypot(a, b) < r - 2 else ("gold nugget rich", 6 if math.hypot(a, b) > r - 1 else 5))), spin)


def porcini(k):
    """Fat pale stems under round brown caps, lighter at the rim."""
    cap = lambda i, r: lambda x, y, z: ("bakelite rich", i + (math.hypot(x, z) > r - 1))
    for x, z, h, r, spin in ((13.5, 15, 5, 6, 15), (23, 21, 3, 3.5, 60)):
        w = 3 if r > 4 else 2
        tiers_of(k, x, z, ((0, 2, w, ("fat rich", 5)), (2, h - 2, w - 0.5, ("fat rich", 6)), (h, 1, r - 1, ("straw rich", 6)), (h + 1, 2, r, cap(3, r)), (h + 3, 1, r - 1, cap(4, 99)), *(((h + 4, 1, r - 2.5, cap(5, 99)),) if r > 4 else ())), spin)


def morel(k):
    """Tall pointed caps pitted like a honeycomb on pale stems."""
    comb = lambda x, y, z: ("bakelite rich", 1) if (int(y) + int(math.floor(x)) * 2 + int(math.floor(z)) * 3) % 4 == 0 else ("bakelite rich", 6 if (int(y) + int(math.floor(x + z))) % 2 else 5)
    for x, z, h, spin in ((13, 15, 4, 20), (20.5, 19, 2, 55)):
        tiers_of(k, x, z, ((0, 4, 1, ("fat rich", 6)), (3, 2, 2.5, comb), (5, h, 3, comb), (5 + h, 2, 2, comb), (7 + h, 2, 1, comb)), spin)


def puffball(k):
    """A big white ball, cracked on top, and a small one beside it."""
    skin = noise(k.rnd.randrange(1 << 30))
    white = lambda i: lambda x, y, z: ("deer pale rich", 4) if skin(x / 1.2, y, z / 1.2) > 0.42 else ("alumina rich", i)
    tiers_of(k, 15, 15, ((0, 1, 4, ("deer pale rich", 4)), (1, 2, 6, white(4)), (3, 4, 7, white(5)), (7, 2, 6, white(6)), (9, 1, 4, white(7))), 20)
    tiers_of(k, 26, 23, ((0, 1, 1.5, ("deer pale rich", 4)), (1, 3, 3, white(5)), (4, 1, 2, white(7))), 50)


def wild_turnip(k):
    """A turnip's purple shoulders out of the ground under a rosette of leaves."""
    tiers_of(k, 16, 16, ((0, 1, 3, ("fat rich", 6)), (1, 1, 3.5, ("amethyst", 1)), (2, 2, 3.5, ("amethyst", 2)), (4, 1, 2.5, ("amethyst", 3))), 10)
    for j in range(7):
        frond(k, (16, 4.6, 16), 360 * j / 7 + k.rnd.uniform(-10, 10), 14 * k.rnd.uniform(0.85, 1.1), 62 if j % 2 else 44, 32, ("fern rich", 2 + j % 2), 5, ("fern rich", 5))


def wild_pumpkin(k):
    """A small ribbed pumpkin among its leaves, which stand on their own stalks."""
    rib = lambda i: lambda x, y, z: ("carrot root rich", i - (int(math.degrees(math.atan2(z, x)) + 180) % 40 < 13))
    tiers_of(k, 16, 16, ((0, 1, 4, rib(2)), (1, 2, 5, rib(4)), (3, 2, 5.5, rib(4)), (5, 1, 4, rib(5)), (6, 3, 1, ("shrub rich", 3))), 15)
    for x, z, h, a in ((24.5, 13, 4, 15), (13, 7, 7, 40), (7, 18.5, 4, 70), (18.5, 25, 7, 100)):
        Carve(k).block((x - 0.5, 0, z - 0.5), (1, h, 1), ("reed spring rich", 5)).put()
        for w, d in ((9, 5), (5, 9)):
            c = Carve(k).block((round(x - w / 2), h, round(z - d / 2)), (w, 1, d), lambda p, q, t, x=x, z=z: ("fern rich", 6 if abs(p - x) < 0.8 or abs(t - z) < 0.8 else 4))
            c.put((8, a, -8), (x, h, z), (0, 0.02 * (w > 5), 0))


# name: (what it is, how it is drawn, its width in the hand in metres; a find that lies on the ground at 32 px a metre: its cell's, as `item`)
ORE = {
    "chalcopyrite": ([("yellow petal rich", 3), ("gold nugget rich", 5), ("yellow petal rich", 2)], ("stone", 1), ("gold nugget rich", 4), ("gold nugget rich", 7)),
    "malachite": ([("malachite rich", 3), ("malachite rich", 5), ("malachite rich", 4)], ("stone", 1), None, None),
    "cassiterite": ([("tin pebble rich", 1), ("tin pebble rich", 3), ("tin pebble rich", 2)], ("anorthosite", 2), ("tin pebble rich", 2), ("glint rich", 5)),
    "hematite": ([("iron pebble rich", 3), ("iron pebble rich", 4), ("steel rich", 2)], None, ("iron pebble rich", 3), ("steel rich", 5)),
    "galena": ([("lead", 3), ("lead", 2), ("galena", 1)], ("limestone", 2), ("lead", 2), ("galena", 2)),
}
MODELS = {
    "loose stone": ("a rounded stone with a little moss on it", stones(((16, 16), (7.5, 8, 6.4), 15), moss=0.4), 1),
    "pebbles": ("three rounded pebbles", stones(((11, 13), (4, 4, 3.4), 20), ((20.4, 18), (5.4, 5, 4.6), -15), ((20.6, 9.6), (3, 3, 2.6), 40), n=2), 1),
    "pebbles.1": ("a pebble and a small one", stones(((18, 17), (5.4, 5, 4.4), 30), ((9.6, 13), (3, 3, 2.6), 0), n=2), 1),
    "copper nugget": ("bright native copper in knobs, verdigris in its creases", nugget("native copper rich", ("verdigris rich", 4)), 0.4),
    "gold nugget": ("a gold nugget in rounded knobs", nugget("gold nugget rich", ("gold nugget rich", 2)), 0.4),
    "tin pebble": ("near black cassiterite crystals in a piece of pale rock", tin_find, 0.4),
    "iron pebble": ("a lump of kidney ore, rust red, its broken end metal grey", iron_find, 0.4),
    "lead pebble": ("bright cubes of galena grown through each other", lead_find, 0.4),
    "pitchblende pebble": ("black knobs of pitchblende on yellow and green rust", pitch_find, 0.4),
    "coal lump": ("sharp black pieces of coal with bright faces", coal, 0.4),
    "charcoal": ("three burnt sticks, grey with ash, their rings to be seen", charcoal, 0.4),
    "coke": ("dull grey lumps full of holes", coke, 0.4),
    "flint": ("a white-rinded nodule broken open, black inside, a flake beside it", flint, 0.7),
    "shells": ("a ribbed scallop and half a blue mussel", shells, 0.6),
    "copper ingot": ("a sloped copper bar, two notches to break it at", ingot("copper", 2, "cut"), "0.18"),
    "bronze ingot": ("a sloped golden bar, a well along its top", ingot("bronze rich", 5, "bar", ("bronze rich", 3)), "0.18"),
    "tin ingot": ("a bright sloped bar, a well along its top", ingot("tin rich", 6, "bar", ("tin rich", 4)), "0.18"),
    "iron ingot": ("a hammered dark bar with rust in its hollows", ingot("wrought iron rich", 5, "bloom"), "0.18"),
    "steel ingot": ("a square sharp billet of blue steel, its ends sawn", ingot("steel", 2, "billet", ("steel", 0)), "0.18"),
    "lead ingot": ("a dull blue pig of two humps with a lug at each end", ingot("lead", 1, "pig"), "0.18"),
    "nickel ingot": ("two thin pale bars joined by a web", ingot("glint rich", 3, "twin", ("glint rich", 1)), "0.18"),
    "aluminium ingot": ("a white bar with lugs to stack it by, a stamp on top", ingot("alumina rich", 5, "tee", ("blue petal rich", 1)), "0.18"),
    "titanium ingot": ("a stepped block of warm grey, two violet bands across it", ingot("iron-nickel", 1, "hip", ("amethyst", 4)), "0.2"),
    "bismuth ingot": ("square stairs of bismuth crystal that shimmer from gold to blue", bismuth, "0.18"),
    "copper plate": ("a copper sheet beaten by hand", plate("copper", 2, "beaten"), "0.23"),
    "bronze plate": ("a golden plate with a raised rim", plate("bronze rich", 5, "bossed"), "0.23"),
    "iron plate": ("a dark plate, its edges ragged and rusty", plate("wrought iron rich", 5, "rough"), "0.23"),
    "steel plate": ("a blue steel floor plate with raised bars", plate("steel", 2, "tread"), "0.23"),
    "lead plate": ("a thick dull sheet, a corner drooping over", plate("lead", 1, "soft"), "0.23"),
    "aluminium plate": ("a white ribbed sheet", plate("alumina rich", 5, "ribbed"), "0.23"),
    "titanium plate": ("a warm grey plate, corners cut, a violet groove and four holes in it", plate("iron-nickel", 1, "cut", ("amethyst", 3)), "0.26"),
    "boiler plate": ("a steel plate with a riveted strip at each end", plate("steel rich", 4, "riveted"), "0.23"),
    "welded plate": ("two steel plates joined by a bright weld, blue and brown from the heat", plate("steel rich", 5, "welded"), "0.26"),
    **{f"crushed {n}": (f"a heap of broken {n}, flat sides and sharp corners", rubble(o, rock), "0.26") for n, (o, rock, _, _) in ORE.items()},
    "crushed bauxite": ("a heap of round red and buff grains", pellets([("bauxite rich", 4), ("bauxite rich", 3), ("fat rich", 4), ("bauxite rich", 5)], 2.4), "0.25"),
    "crushed fluorite": ("a heap of clear violet and green pieces", rubble([("amethyst", 3), ("amethyst", 4), ("foxfire", 3), ("amethyst", 2)]), "0.25"),
    "crushed pitchblende": ("a heap of black pieces with yellow and green rust", rubble([("pitchblende pebble rich", 1), ("pitchblende pebble rich", 2), ("acid rich", 4), ("pitchblende pebble rich", 1)]), "0.26"),
    "copper concentrate": ("golden copper sand in a wooden pan", pan(ORE["chalcopyrite"][2], ORE["chalcopyrite"][3]), "0.25"),
    "tin concentrate": ("near black tin sand in a wooden pan", pan(ORE["cassiterite"][2], ORE["cassiterite"][3]), "0.25"),
    "iron concentrate": ("dark red iron sand in a wooden pan", pan(ORE["hematite"][2], ORE["hematite"][3]), "0.25"),
    "lead concentrate": ("blue grey lead sand in a wooden pan", pan(ORE["galena"][2], ORE["galena"][3]), "0.25"),
    "alumina": ("white powder in an open paper sack with a blue mark", sack(("alumina rich", 6), ("blue petal rich", 1)), "0.22"),
    "cryolite": ("a white salt in a glass jar, a green mark on its label", jar(("rock crystal", 4), ("foxfire", 2), ("rock crystal", 5)), "0.18"),
    "thorium oxide": ("a pale powder in a glass jar, a yellow mark on its label", jar(("fat rich", 6), ("yellow petal rich", 4)), "0.18"),
    "rare earth oxide": ("a tray of three heaps: rose, green and yellow", oxides, "0.28"),
    "reduced ilmenite": ("a heap of round black and grey pellets", pellets([("ilmenite", 1), ("steel rich", 2), ("ilmenite", 2), ("ash", 1)], 2.2), "0.25"),
    "quartz": ("a heap of clear quartz pieces", rubble([("rock crystal", 3), ("rock crystal", 4), ("rock crystal", 2)], ("quartzite", 3)), "0.25"),
    "yellowcake": ("bright yellow powder in an open steel drum with a yellow and black band", drum_of(("yellow petal rich", 4), ("yellow petal rich", 4)), "0.2"),
    "silicon wafer": ("a round slice shining in all colours, a grid of chips on it", wafer, "0.24"),
    "silicon boule": ("one long dark crystal, a neck at one end and a cone at the other", boule, "0.42"),
    "chip": ("a black package with a bright die in its middle, gold legs all round", chip, "0.15"),
    "circuit board": ("a bare green board with gold traces, a hole in each corner", circuit_board, "0.3"),
    "control board": ("a green board with a chip, lamps, cans and a row of gold pins on it", control_board, "0.3"),
    "memory": ("a long green stick of four chips, gold contacts along one side", memory, "0.34"),
    "multimeter": ("a yellow meter with a green window, a round knob, a red and a black lead", multimeter, "0.2"),
    "plastic": ("three shining brown sheets of bakelite, askew", plastic, "0.24"),
    "diesel": ("a red jerrycan with an X in its flank", jerrycan("mandrill red rich", 4), "0.23"),
    "kerosene": ("a blue jerrycan with an X in its flank", jerrycan("mandrill blue rich", 4), "0.23"),
    "lubricant": ("a brass oil can with a long spout", oil_can, "0.28"),
    "naphtha": ("a clear yellow spirit in a square glass bottle, a flame on its label", flagon, "0.17"),
    "sulfuric acid": ("a glass jug of amber acid in a wooden crate", carboy, "0.22"),
    "heavy residue": ("an open black drum, thick brown oil run down its side", tar_drum, "0.23"),
    "bitumen": ("a round-edged slab of black shining tar", bitumen, "0.22"),
    "bread": ("a brown loaf with three slashes in its crust", bread, "0.25"),
    "raw meat": ("a red cut on the bone with a rim of fat", meat(False), "0.24"),
    "cooked meat": ("a brown cut on the bone with grill marks", meat(True), "0.24"),
    "berries": ("a handful of round red berries on two leaves", berries, "0.24"),
    "apple": ("a red apple, yellow round its stalk, a leaf on it", apple, "0.2"),
    "orange": ("an orange with a green star where it hung", orange, "0.19"),
    "mango": ("a mango on its side, green, gold and red", mango, "0.23"),
    "cherries": ("two dark cherries on stalks that meet at a leaf", cherries, "0.2"),
    "dates": ("long brown shining dates in a heap", dates, "0.22"),
    "raspberries": ("raspberries of small beads with green collars", raspberries, "0.2"),
    "blueberries": ("pale blue berries, a dark crown on each", blueberries, "0.22"),
    "cranberries": ("small dark oval berries with stiff leaves", cranberries, "0.22"),
    "strawberries": ("three pointed strawberries with yellow seeds", strawberries, "0.22"),
    "prickly pears": ("two barrel-shaped cactus fruits, one cut open", prickly_pears, "0.22"),
    "potato": ("two knobbly potatoes with dark eyes", potato, "0.24"),
    "turnip": ("a round white root, purple over its shoulders", turnip, "0.2"),
    "pumpkin": ("a squat ribbed pumpkin with a bent stalk", pumpkin, "0.3"),
    "corn": ("a cob with its husk pulled back", corn, "0.28"),
    "fibre cap": ("a round cap of plaited grass with a brim and a leather band", cap("fibre"), "0.34"),
    "fibre shirt": ("a shirt of plaited grass with short sleeves and a cord round it", top("fibre"), "0.42"),
    "fibre pants": ("trousers of plaited grass under a leather belt", trousers("fibre"), "0.3"),
    "fibre boots": ("a pair of plaited boots wound with leather", boots("fibre"), "0.34"),
    "leather cap": ("a leather cap with fur round it and flaps for the ears", cap("leather"), "0.3"),
    "leather chestpiece": ("a leather jerkin laced in front, pads on its shoulders", top("leather"), "0.42"),
    "leather pants": ("leather trousers with patched knees and a buckle", trousers("leather"), "0.3"),
    "leather boots": ("a pair of laced leather boots with fur at the top", boots("leather"), "0.34"),
    **{f"{m} boots": (f"a pair of plate boots in {m}: lames over the toes, open at the top, a strap and buckle", sabatons(m), "0.36") for m in PLATES},
    "solder": ("a narrow wooden reel of thick bright wire", solder, "0.2"),
    "banana": ("a hand of three bananas that bend out from one stem", bananas, "0.3"),
    "nacre": ("a broken piece of a big shell, bright bands bent round one corner", mother_of_pearl, "0.24"),
    "life support unit": ("a white rack with an oxygen bottle, a fan and a loop of water in its open front", life_support, 0.6),
    "steel drill bit": ("a twisted steel drill bit with a point", twist_drill, "0.3"),
    "mushroom": ("a red cap with white warts on a ringed stem, a young one beside it", toadstool, 0.5),
    "chanterelle": ("three golden funnels", chanterelle, 0.75),
    "porcini": ("two fat stems under round brown caps", porcini, 0.7),
    "morel": ("two pointed caps pitted like honeycomb", morel, 0.75),
    "puffball": ("a big white ball and a small one", puffball, 0.6),
    "wild turnip": ("purple shoulders out of the ground under a rosette of leaves", wild_turnip, 1),
    "wild pumpkin": ("a small ribbed pumpkin among leaves on stalks", wild_pumpkin, 1),
    "raw fish": ("a green-backed fish on its side", catch(False), "0.32"),
    "cooked fish": ("a fish on its side, browned, with grill marks", catch(True), "0.32"),
    "hide": ("a hide laid out, four legs and a neck, a pale stripe down its back", pelt, "0.42"),
    "leather": ("three tanned skins folded and tied with a cord", leather, "0.25"),
    "line coil": ("a wooden reel of copper wire", coil, "0.2"),
    "cut gear": ("a toothed steel wheel with a hub and a keyed bore", gear, "0.21"),
    "ball bearing": ("two bright rings with steel balls between them", bearing, "0.18"),
    "iron rivet": ("three rivets with round heads", rivets, "0.12"),
    "sulfur": ("a heap of yellow powder with crystals in it", crystals_of(("yellow petal rich", 5), ("sulfur", 3)), "0.26"),
    "wheat grain": ("three golden ears of wheat on short stalks that cross", wheat_ears, "0.36"),
    "aluminium case": ("a ribbed metal case with black corners, two latches and a handle", flight_case, 0.5),
    "blown glass": ("a clear glass bulb on its neck", bulb, 0.35),
    "cobalt": ("broken plates of a blue grey metal", cobalt_chips, "0.3"),
    "depleted uranium": ("three dark heavy rods, a yellow band round each", penetrator, "0.32"),
    "europium": ("a soft pale metal under oil in a stoppered jar", under_oil(("alumina rich", 5), ("red petal rich", 5)), "0.22"),
    "iridium": ("heavy bright beads in a dark dish", beads, "0.24"),
    "samarium": ("a crust of long silver crystals, yellow at their tips", needles, "0.26"),
    "refined copper": ("a thick bright sheet with a knobbly face, hung from a bar by two loops", cathode, 0.4),
    "graphite": ("three six-sided black blocks, a hole through each", moderator, "0.32"),
    "sulfide ceramic": ("an ochre tile pierced as a honeycomb, copper along two sides", comb_tile, "0.26"),
    "satellite bus": ("a gold foil box between two short wings, an aerial on top", satellite("bus"), 0.4),
    "mapping satellite": ("a gold foil box under a wide white telescope", satellite("mapping"), 0.4),
    "relay satellite": ("a gold foil box between two white dishes that look apart", satellite("relay"), 0.4),
    "survey satellite": ("a gold foil box with a long boom, a red weight at its end", satellite("survey"), 0.4),
    "weather satellite": ("a drum clad in sun cells, an eye in its side and a white dish on top", satellite("weather"), 0.4),
    "power satellite": ("a gold foil box between two long wings, a copper net in front", satellite("power"), 0.35),
    "space suit": ("a white suit, a round helmet with a gold visor, a red band on each arm, tanks on its back", space_suit, 0.6),
    "storm suit": ("a rust red suit, a hood over a mask with two round filters", storm_suit, 0.6),
    "hard suit": ("a titanium shell of rings with ball shoulders, one round bolted port and claws", hard_suit, 0.6),
    "belt suit": ("a lead suit, a mantle over its shoulders and an apron, both edged yellow", belt_suit, 0.6),
    "mirror suit": ("a silver suit under a round sunshade, gold beneath", mirror_suit, 0.6),
    **{f"{n} sapling": (what, draw, 1) for n, what, draw in (
        ("oak", "a sturdy stem under a round dark crown", tree((((16.5, 13, 16.5), (6.4, 4.6, 6)), ((13, 10.4, 18), (3.6, 2.8, 3.4)), ((20.5, 11, 14), (3.6, 2.8, 3.4))), "oak leaves rich", 3, "oak bark rich", 2, 11, 2)),
        ("broadleaf", "a stem with a high round light green crown", tree((((16.5, 15, 16.5), (5.4, 5.4, 5.4)), ((18.5, 10, 18), (2.8, 2, 2.8))), "broadleaf leaves rich", 4, "broadleaf bark rich", 3, 12)),
        ("birch", "a white stem with thin clumps of light leaves", birch),
        ("willow", "a crown that hangs in strings almost to the ground", weeping),
        ("spruce", "four dark skirts of needles to a point", tiers("spruce leaves rich", 3, "log bark rich", 2, ((3, 7.6), (7, 6.2), (11, 4.8), (15, 3.4)), 16)),
        ("pine", "a red stem with round brushes of needles", pine),
        ("acacia", "a forked stem under a flat wide roof of leaves", umbrella),
        ("jungle tree", "a tall stem with big shining leaves", leaf_pairs(("jungle leaves rich", 3), 21, ("log bark rich", 3), 11, 5, 5, 34, 30, ("jungle leaves rich", 6))),
        ("rubber tree", "a grey stem with long dark leaves in pairs", leaf_pairs(("rubber leaves rich", 2), 19, ("rubber bark rich", 3), 9, 4, 4, 58, 34, ("terracotta rich", 4))),
        ("palm", "a crown of green fronds on a short ringed trunk", fronds(("palm leaves rich", 3), 8, 7, ("palm bark rich", 2), 15)),
        ("date palm", "a stiff crown of grey green fronds on a shaggy trunk", fronds(("willow leaves rich", 2), 9, 5, ("palm bark rich", 1), 14, 62, 30, 3, None, True)),
        ("bamboo", "five young canes with narrow leaves", canes),
        ("apple tree", "a round crown with white blossom", tree((((16.5, 13.4, 16.5), (5.8, 4.8, 5.8)), ((20, 10, 18.5), (2.8, 2.2, 2.8))), "birch leaves spring rich", 2, "broadleaf bark rich", 3, 10, 1, (("white petal rich", 7), 0.1))),
        ("cherry tree", "a crown covered in pink blossom", tree((((16.5, 14, 16.5), (5.6, 4.6, 5.6)), ((12.6, 11, 15), (3, 2.4, 3))), "oak leaves rich", 4, "scoria", 2, 11, 1, (("spinel", 4), 0.45))),
        ("orange tree", "a tight round crown with small oranges in it", tree((((16.5, 13, 16.5), (5.6, 5.6, 5.6)),), "jungle leaves rich", 2, "broadleaf bark rich", 3, 9, 1, (("ember rich", 5), 0.06), 0.04)),
        ("mango tree", "a heavy dark crown in three tufts, its young leaves red", tree((((16.5, 14.5, 16.5), (5, 4.2, 5)), ((12.4, 10.4, 14.4), (3.4, 3.2, 3.4)), ((20.4, 10.8, 18.8), (3.4, 3.2, 3.4))), "rubber leaves rich", 2, "broadleaf bark rich", 3, 10, 1, (("meat rich", 5), 0.16))),
    )},
    "banana plant sapling": ("broad pale green paddles out of a soft stem", fronds(("broadleaf leaves rich", 4), 6, 8, ("reed spring rich", 5), 16, 66, 34, 6, ("broadleaf leaves rich", 7)), 1),
}


if __name__ == "__main__":
    for name in sys.argv[1:] or MODELS:
        what, draw, wide = MODELS[name]
        k = box.Kit(name, what)
        k.tool = "tools/item-models.py"
        draw(k)
        if isinstance(wide, str):
            span = [max(b[0][a] + b[1][a] for b in k.boxes) - min(b[0][a] for b in k.boxes) for a in (0, 2)]
            wide = round(float(wide) * 32 / max(span), 3)
        k.item = None if wide == 1 else wide
        k.write()
        print(name, len(k.boxes))
