"""Paints Terra's wild flowers, mushrooms, berries and fruit trees: the models and paintings of data/models and the leaves
of data/textures/hd, palette colours only.

    python tools/paint_plants.py [name ...]      # paints them, adds them to data/drafts.txt; no name: every one ("apple leaves": a tree's)

A flower is cheap to draw: two crossed cards with its stems, and a few small ones lying across them for its heads. Same
names, same pictures: the dice are seeded by the name. One redrawn by hand should be taken out of the lists here.
"""
import colorsys, math, pathlib, random, sys, tomllib, zlib
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
PALETTE = [tuple(int(c["rgb"][i:i + 2], 16) for i in (1, 3, 5)) for c in tomllib.loads((ROOT / "data/palette.toml").read_text(encoding="utf-8"))["colour"]]
SNAPPED = {}


def snap(c):
    """The palette's nearest colour, by eye (green counts most, red and blue less)."""
    c = tuple(max(0, min(255, int(v))) for v in c[:3])
    if c not in SNAPPED:
        SNAPPED[c] = min(PALETTE, key=lambda p: 3 * (p[0] - c[0]) ** 2 + 4 * (p[1] - c[1]) ** 2 + 2 * (p[2] - c[2]) ** 2)
    return SNAPPED[c]


def ramp(rgb, n=5):
    """n tones of a colour, dark to light: the dark ones cooler, the light ones warmer."""
    h, l, s = colorsys.rgb_to_hls(*(int(rgb[i:i + 2], 16) / 255 for i in (1, 3, 5)))
    out = []
    for k in range(n):
        t = k / (n - 1) * 2 - 1
        out.append(tuple(v * 255 for v in colorsys.hls_to_rgb(h, max(0.04, min(0.95, l * (1 + 0.55 * t) if t < 0 else l + (1 - l) * 0.45 * t)), s)))
    return out


class Sheet:
    """A picture w x h, its pixels empty until painted; y 0 is its top."""

    def __init__(self, w, h):
        self.w, self.h, self.px = w, h, {}

    def dot(self, x, y, c):
        x, y = round(x), round(y)
        if 0 <= x < self.w and 0 <= y < self.h:
            self.px[x, y] = snap(c)

    def line(self, x0, y0, x1, y1, c, bend=0.0):
        n = max(2, int(max(abs(x1 - x0), abs(y1 - y0)) * 1.5))
        for k in range(n + 1):
            t = k / n
            self.dot(x0 + (x1 - x0) * t + bend * math.sin(math.pi * t), y0 + (y1 - y0) * t, c)

    def blob(self, x, y, rx, ry, tones, rnd=None):
        """A round thing lit from its upper left."""
        for yy in range(math.floor(y - ry), math.ceil(y + ry) + 1):
            for xx in range(math.floor(x - rx), math.ceil(x + rx) + 1):
                u, v = (xx - x) / max(rx, 0.5), (yy - y) / max(ry, 0.5)
                if u * u + v * v <= 1.05:
                    k = 0.5 - 0.42 * (u * 0.6 + v * 0.8) + (rnd.uniform(-0.12, 0.12) if rnd else 0)
                    self.dot(xx, yy, tones[max(0, min(len(tones) - 1, int(k * len(tones))))])


class Kit:
    """A model being built: painted boxes and the sheet their pictures are packed on."""

    def __init__(self, name, what, item=None):
        self.name, self.what, self.item = name, what, item
        self.rnd = random.Random(zlib.crc32(name.encode()))
        self.boxes, self.faces = [], []

    def box(self, at, size, paint, turn=None):
        """A box, its lowest corner and size in pixels; paint(face, u, v, w, h) gives a pixel's colour or None."""
        w, h, d = size
        s = Sheet(2 * (w + d), d + h)
        for face, x, y, fw, fh in (("+y", d, 0, w, d), ("-y", d + w, 0, w, d), ("+x", 0, d, d, h), ("+z", d, d, w, h), ("-x", d + w, d, d, h), ("-z", 2 * d + w, d, w, h)):
            for v in range(fh):
                for u in range(fw):
                    c = paint(face, u, v, fw, fh)
                    if c is not None:
                        s.dot(x + u, y + v, c)
        self.boxes.append((at, size, turn, s))

    def card(self, sheet, at, turn=None, flat=False):
        """A sheet standing in the cell (its middle's foot at `at`), or lying `flat` (its middle at `at`)."""
        x, y, z = at
        w, h = sheet.w, sheet.h
        if flat:
            s = Sheet(2 * (w + h), h)
            s.px = {(u + h, v): c for (u, v), c in sheet.px.items()}
            self.boxes.append(((x - w / 2, y, z - h / 2), (w, 0, h), turn, s))
        else:
            s = Sheet(2 * w, h)
            s.px = dict(sheet.px)
            self.boxes.append(((x - w / 2, y, z), (w, h, 0), turn, s))

    def write(self):
        place, x, y, row, wide = [], 0, 0, 0, max(64, max(b[3].w for b in self.boxes))
        for b in self.boxes:
            s = b[3]
            if x + s.w > wide:
                x, y, row = 0, y + row, 0
            place.append((x, y))
            x, row = x + s.w, max(row, s.h)
        im = Image.new("RGBA", (wide, y + row))
        lines = [f"# A draft {self.name} (listed in data/drafts.txt), painted by tools/paint_plants.py: {self.what}.", 'colours = ["grass"]']
        lines += [f"item = {self.item}"] if self.item else []
        lines += ["", "[[part]]", 'name = "body"', "box = [1, 1, 1]", 'voxels = "."']
        for (at, size, turn, s), (ox, oy) in zip(self.boxes, place):
            for (u, v), c in s.px.items():
                im.putpixel((ox + u, oy + v), c + (255,))
            lines += ["", "[[part.boxes]]", f"at = {[round(float(v), 2) for v in at]}", f"size = {list(size)}"]
            lines += [f"turn = {[round(float(v), 2) for v in turn]}"] if turn else []
            lines += [f"uv = [{ox}, {oy}]"]
        im.save(ROOT / f"data/models/{self.name}.png")
        (ROOT / f"data/models/{self.name}.toml").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
        draft(f"data/models/{self.name}.toml")


def draft(line):
    f = ROOT / "data/drafts.txt"
    have = f.read_text(encoding="utf-8")
    if line not in have.splitlines():
        f.write_text(have + line + "\n", encoding="utf-8", newline="\n")


GREEN, DEEP, PALE, GREY = ramp("#4f9a3a"), ramp("#2f6b2c"), ramp("#86b04a"), ramp("#6f9a62")


# --- flowers ---------------------------------------------------------------------------------------------------------

def blade(s, x, y, dx, high, tones, rnd):
    """A leaf from the ground at x, arching over to one side."""
    s.line(x, y, x + dx, y - high, tones[rnd.choice((1, 2, 3))], bend=dx * 0.3)
    s.line(x + 1, y, x + dx * 0.8 + 1, y - high * 0.7, tones[1], bend=dx * 0.3)


def clump(k, w, h, stems, head, top=None, leaves=6, high=0.4, green=GREEN, stem=None):
    """Two crossed cards of stems with their heads painted on (`head(sheet, x, y, rnd)`, y the stem's top), a tuft of
    leaves at the foot, and `top`, a sheet lying across the tallest heads so they show from above too."""
    rnd, tops = k.rnd, []
    for a in (0, 1):
        s = Sheet(w, h)
        for _ in range(leaves):
            x = rnd.uniform(w * 0.25, w * 0.75)
            blade(s, x, h - 1, rnd.uniform(-0.3, 0.3) * w, rnd.uniform(0.5, 1.0) * high * h, green, rnd)
        for n in range(stems):
            x0 = w * (n + 0.5) / stems
            foot, tip = w / 2 + (x0 - w / 2) * 0.45, x0 + rnd.uniform(-1, 1)
            y = rnd.uniform(0.0, 0.28) * h + 4
            s.line(foot, h - 1, tip, y, (stem or green)[2], bend=rnd.uniform(-1.5, 1.5))
            head(s, tip, y, rnd)
            tops.append(((tip - w / 2), h - y, a))
        k.card(s, (16, 0, 16), (0, 45 + 90 * a, 0))
    if top:
        for x, y, a in sorted(tops, key=lambda t: -t[1])[:3]:
            t = math.radians(45 + 90 * a)
            k.card(top(rnd), (16 + x * math.cos(t), y, 16 - x * math.sin(t)), (rnd.uniform(-18, 18), rnd.uniform(0, 90), rnd.uniform(-18, 18)), flat=True)


def star(petals, eye, r=4, n=5):
    """A flower seen from above: n petals round an eye."""
    def make(rnd):
        s = Sheet(2 * r + 1, 2 * r + 1)
        turn = rnd.uniform(0, 6)
        for y in range(s.h):
            for x in range(s.w):
                u, v = x - r, y - r
                d, a = math.hypot(u, v), math.atan2(v, u) + turn
                if d <= r * (0.72 + 0.32 * math.cos(n * a)) + 0.3:
                    s.dot(x, y, petals[max(0, min(4, int(1.6 + d / r * 2.4)))])
                if d <= r * 0.3:
                    s.dot(x, y, eye)
        return s
    return make


def cup(tones, rx, ry, eye=None):
    """A flower seen from the side."""
    def head(s, x, y, rnd):
        s.blob(x, y, rx, ry, tones, rnd)
        if eye:
            s.dot(x, y, eye)
    return head


def spire(tones, long, wide=2.0, step=2, gap=0.0):
    """Blossoms down the stem from its top, wider lower down."""
    def head(s, x, y, rnd):
        for n in range(0, long, step):
            w = 0.6 + (wide - 0.6) * min(1.0, n / long * 1.6)
            for side in (-1, 1):
                if rnd.random() >= gap:
                    s.blob(x + side * w * 0.8, y + n, w * 0.8, step * 0.55, tones, rnd)
    return head


def bells(tones):
    """A stem's tip hanging over with bells down one side."""
    def head(s, x, y, rnd):
        side = rnd.choice((-1, 1))
        for n in range(5):
            bx, by = x + side * (2.8 - n * 0.5), y + 1 + n * 2.7
            s.line(x, by - 2, bx, by - 1, DEEP[2])
            s.blob(bx, by + 0.5, 1.5, 1.6, tones, rnd)
            s.blob(x - side * 1.4, by + 1.6, 1.0, 1.4, tones, rnd)
    return head


YELLOW, GOLD, WHITE = ramp("#f0cc3a"), ramp("#e29a28"), ramp("#e6e4da")


def bluebell(k):
    clump(k, 24, 22, 4, bells(ramp("#6a68dc")), leaves=7, high=0.4, green=DEEP)


def anemone(k):
    clump(k, 24, 11, 4, cup(WHITE, 1.8, 1.2, YELLOW[3]), star(WHITE, YELLOW[3], 4, 6), leaves=9, high=0.7)


def foxglove(k):
    clump(k, 20, 40, 2, spire(ramp("#b8478f"), 22, 3.0, 3), leaves=9, high=0.35, green=DEEP)


def cornflower(k):
    clump(k, 24, 24, 4, cup(ramp("#3f63d6"), 2.2, 1.8), star(ramp("#4468dc"), ramp("#37257c")[1], 3, 8), leaves=5, green=GREY)


def tulip(tones):
    def make(k):
        clump(k, 22, 18, 3, cup(tones, 2.0, 2.8), leaves=6, high=0.6, green=GREY)
    return make


def heather(k):
    clump(k, 28, 17, 8, spire(ramp("#a75a9e"), 9, 1.5, 2, 0.15), leaves=9, high=0.5, green=DEEP, stem=ramp("#5c4a34"))
    k.card(tuft(k.rnd, 20, ramp("#a75a9e"), DEEP), (16, 11, 16), (6, 20, -5), flat=True)


def tuft(rnd, w, tones, green, share=0.5):
    """A round patch of blossom seen from above."""
    s = Sheet(w, w)
    for y in range(w):
        for x in range(w):
            if math.hypot(x - w / 2 + 0.5, y - w / 2 + 0.5) < w / 2 * rnd.uniform(0.62, 1.05):
                s.dot(x, y, rnd.choice(tones[1:]) if rnd.random() < share else rnd.choice(green[:4]))
    return s


def arctic_poppy(k):
    clump(k, 24, 15, 4, cup(ramp("#eadb5c"), 2.4, 1.6), star(ramp("#eadb5c"), PALE[1], 3, 4), leaves=7, high=0.35, green=GREY)


def cotton_grass(k):
    clump(k, 26, 23, 6, cup(ramp("#eceae0"), 2.0, 2.6), leaves=9, high=0.6, green=PALE)


def fireweed(k):
    clump(k, 24, 40, 4, spire(ramp("#cb3f93"), 17, 2.6, 2, 0.1), leaves=12, high=0.55, green=GREEN)


def iris(k):
    def head(s, x, y, rnd):
        s.blob(x, y, 1.0, 2.6, YELLOW, rnd)
        for side in (-1, 1):
            s.blob(x + side * 2.2, y + 1.6, 1.4, 1.6, YELLOW, rnd)
            s.dot(x + side * 2, y + 1, GOLD[1])
    clump(k, 26, 32, 3, head, leaves=12, high=0.85, green=DEEP)


def thrift(k):
    clump(k, 24, 13, 5, cup(ramp("#dc86ae"), 2.2, 1.7), leaves=12, high=0.45, green=GREEN)


def desert_marigold(k):
    clump(k, 24, 15, 4, cup(YELLOW, 2.4, 1.4), star(YELLOW, GOLD[2], 3, 9), leaves=8, high=0.4, green=GREY)


def rosette(k, n, long, wide, tones, rise):
    """Thick leaves from the heart outward."""
    for a in range(n):
        s = Sheet(wide, long)
        for y in range(long):
            half = wide / 2 * min(1.0, (y + 1) / long * 1.7)
            for x in range(wide):
                if abs(x + 0.5 - wide / 2) <= half:
                    s.dot(x, y, tones[3 if abs(x + 0.5 - wide / 2) < half * 0.4 else 2 if (x + y) % 5 else 4])
        # leaned out from its foot: a card turns about its middle, so its middle is set out by half its length
        t, r = math.radians(360 / n * a + 10), math.radians(rise)
        out, up = long / 2 * math.cos(r), long / 2 * math.sin(r)
        k.card(s, (16 + out * math.sin(t), max(0.0, up - long / 2), 16 + out * math.cos(t)), (90 - rise, math.degrees(t), 0))


def aloe(k):
    rosette(k, 6, 13, 5, ramp("#6f9a6a"), 42)
    s = Sheet(9, 30)
    s.line(4, 29, 4, 4, ramp("#8a6a4a")[2])
    spire(ramp("#e0602c"), 14, 2.6, 2)(s, 4, 2, k.rnd)
    k.card(s, (16, 0, 16), (0, 20, 0))
    k.card(s, (16, 0, 16), (0, 110, 0))


def bush_cards(k, w, h, green, spots, n=2):
    """A round bush on crossed cards: leaves in lobes, `spots(sheet, x, y, rnd)` on it here and there."""
    rnd = k.rnd
    for a in range(n):
        s = Sheet(w, h)
        for _ in range(14):
            s.line(w / 2, h - 1, rnd.uniform(w * 0.2, w * 0.8), h * 0.45, ramp("#5b4630")[1])
        for _ in range(int(w * h / 13)):
            t, r = rnd.uniform(0, math.tau), math.sqrt(rnd.random())
            x, y = w / 2 + r * math.cos(t) * (w / 2 - 2), h * 0.43 + r * math.sin(t) * (h * 0.43 - 2)
            lit = 0.55 - (y / h - 0.4) * 0.9 + rnd.uniform(-0.2, 0.2)
            s.blob(x, y, rnd.uniform(1.2, 2.2), rnd.uniform(0.8, 1.6), [green[max(0, min(4, int(lit * 5) + d))] for d in (-1, 0, 1)], rnd)
        for _ in range(int(w * h / 48)):
            t, r = rnd.uniform(0, math.tau), math.sqrt(rnd.random())
            spots(s, w / 2 + r * math.cos(t) * (w / 2 - 3), h * 0.45 + r * math.sin(t) * (h * 0.42 - 2), rnd)
        k.card(s, (16, 0, 16), (0, 45 + 180 / n * a, 0))
    t = Sheet(int(w * 0.75), int(w * 0.75))
    for _ in range(int(t.w * t.w / 7)):
        a, r = rnd.uniform(0, math.tau), math.sqrt(rnd.random()) * (t.w / 2 - 2)
        t.blob(t.w / 2 + r * math.cos(a), t.w / 2 + r * math.sin(a), rnd.uniform(1.2, 2.2), rnd.uniform(1, 2), green[rnd.choice((1, 2)):][:3], rnd)
    for _ in range(int(t.w * t.w / 45)):
        a, r = rnd.uniform(0, math.tau), math.sqrt(rnd.random()) * (t.w / 2 - 3)
        spots(t, t.w / 2 + r * math.cos(a), t.w / 2 + r * math.sin(a), rnd)
    k.card(t, (16, h * 0.62, 16), (5, 15, -4), flat=True)


def hibiscus(k):
    red = ramp("#dc2f4a")

    def flower(s, x, y, rnd):
        s.blob(x, y, 2.6, 2.4, red, rnd)
        s.dot(x, y, YELLOW[3])
        s.dot(x + 1, y - 1, YELLOW[4])
    bush_cards(k, 32, 30, DEEP, flower)


def orchid(k):
    pink = ramp("#d873c4")

    def head(s, x, y, rnd):
        for n in range(4):
            side = 1 if n % 2 else -1
            s.blob(x + side * 1.8, y + n * 2.6, 1.8, 1.3, pink, rnd)
            s.dot(x + side * 1.8, y + n * 2.6, WHITE[4])
    clump(k, 22, 20, 3, head, leaves=6, high=0.4, green=DEEP)


def edelweiss(k):
    clump(k, 20, 10, 3, cup(WHITE, 2.4, 1.1, YELLOW[2]), star(WHITE, YELLOW[2], 4, 7), leaves=6, high=0.6, green=GREY)


def gentian(k):
    clump(k, 20, 9, 4, cup(ramp("#2740c0"), 1.6, 2.0), star(ramp("#2f4ad0"), WHITE[3], 3, 5), leaves=8, high=0.6, green=DEEP)


def sunflower(k):
    """One tall stem and its broad head, turned to one side."""
    s = Sheet(24, 50)
    s.line(12, 49, 12, 6, GREEN[2])
    s.line(13, 49, 13, 6, GREEN[1])
    for y, side in ((40, -1), (34, 1), (27, -1), (20, 1)):
        s.blob(12 + side * 6, y, 4.5, 2.4, GREEN, k.rnd)
        s.line(12, y + 2, 12 + side * 4, y, GREEN[1])
    for a in (20, 110):
        k.card(s, (16, 0, 16), (0, a, 0))
    f = star(YELLOW, ramp("#5a3a1c")[1], 8, 14)(k.rnd)
    for y in range(17):
        for x in range(17):
            d = math.hypot(x - 8, y - 8)
            if d < 4.2:
                f.dot(x, y, ramp("#5a3a1c")[1 if (x + y) % 2 else 2 + (d < 2)])
    k.card(f, (16, 37, 18), (-28, 20, 0))


FLOWERS = {
    "bluebell": ("violet bells hanging from bent stems", bluebell),
    "wood anemone": ("low white stars", anemone),
    "foxglove": ("tall spires of purple bells", foxglove),
    "cornflower": ("blue ragged heads", cornflower),
    "wild tulip": ("red cups", tulip(ramp("#d8382e"))),
    "wild tulip.1": ("yellow cups", tulip(ramp("#eebf2c"))),
    "wild tulip.2": ("pink cups", tulip(ramp("#e07aa0"))),
    "heather": ("a low cushion of purple sprigs", heather),
    "arctic poppy": ("pale yellow cups", arctic_poppy),
    "cotton grass": ("white tufts on thin stalks", cotton_grass),
    "fireweed": ("tall magenta spires", fireweed),
    "yellow iris": ("yellow flags among sword leaves", iris),
    "sea thrift": ("pink balls over a cushion", thrift),
    "desert marigold": ("yellow heads over grey leaves", desert_marigold),
    "aloe": ("a rosette of thick leaves under an orange spike", aloe),
    "hibiscus": ("a bush with red flowers", hibiscus),
    "orchid": ("pink sprays", orchid),
    "edelweiss": ("woolly white stars", edelweiss),
    "gentian": ("deep blue trumpets", gentian),
    "sunflower": ("one broad head on a tall stem", sunflower),
}


# --- mushrooms, berries and fruit -------------------------------------------------------------------------------------

def skin(tones, rnd, spot=None, share=0.0):
    """A box's paint: lit from above, grained, `spot` on a share of its pixels."""
    def paint(face, u, v, w, h):
        k = {"+y": 3.4, "-y": 0.6}.get(face, 2.9 - 1.6 * v / max(1, h - 1)) + rnd.uniform(-0.5, 0.5)
        if spot and rnd.random() < share:
            return spot
        return tones[max(0, min(4, int(k)))]
    return paint


def ball(k, x, y, z, r, tones, squash=1.0, spot=None, share=0.0, turn=None):
    """A round thing of three boxes, its foot's middle at (x, y, z)."""
    p, h, c = skin(tones, k.rnd, spot, share), max(2, round(2 * r * squash)), max(1, round(r * 0.5))
    k.box((x - r, y + c / 2, z - r + c), (2 * r, max(1, h - c), 2 * r - 2 * c), p, turn)
    # (a fifth of a pixel off each other, so that no two faces lie in one plane)
    k.box((x - r + c, y + c / 2 + 0.2, z - r), (2 * r - 2 * c, max(1, h - c), 2 * r), p, turn)
    k.box((x - r + c + 0.2, y, z - r + c + 0.2), (2 * r - 2 * c, h, 2 * r - 2 * c), p, turn)


def sprig(k, x, y, z, stem="#5b4630"):
    """A fruit's stalk and leaf."""
    k.box((x - 0.5, y, z - 0.5), (1, 3, 1), skin(ramp(stem), k.rnd))
    s = Sheet(5, 3)
    s.blob(2, 1, 2.4, 1.2, GREEN, k.rnd)
    k.card(s, (x + 2.5, y + 2, z), (0, 25, 20), flat=True)


CREAM, BROWN = ramp("#dccfae"), ramp("#7a4f2c")


def shroom(k, x, z, stem, cap, high, wide, thick, pale=CREAM, spot=None, share=0.0):
    """A stem and its cap, `wide` across; the cap's underside pale."""
    p = skin(cap, k.rnd, spot, share)
    k.box((x - stem / 2, 0, z - stem / 2), (stem, high, stem), skin(pale, k.rnd))
    k.box((x - wide / 2, high, z - wide / 2), (wide, thick, wide), lambda f, u, v, w, h: pale[1 + (u + v) % 2] if f == "-y" else p(f, u, v, w, h))
    k.box((x - wide / 2 + 2, high + thick, z - wide / 2 + 2), (wide - 4, max(1, thick - 1), wide - 4), p)


def chanterelle(k):
    gold = ramp("#e8a02c")
    for x, z, h, w in ((12, 14, 5, 9), (20, 18, 4, 8), (14, 21, 3, 6)):
        k.box((x - 1.5, 0, z - 1.5), (3, h, 3), skin(gold[1:] + gold[-1:], k.rnd))
        k.box((x - w / 2 + 1, h - 1, z - w / 2 + 1), (w - 2, 2, w - 2), skin(gold, k.rnd))
        k.box((x - w / 2, h + 1, z - w / 2), (w, 1, w), lambda f, u, v, a, b: gold[1 if 2 < u < a - 3 and 2 < v < b - 3 else 3 + (u * v) % 2])


def porcini(k):
    shroom(k, 14, 15, 5, BROWN, 6, 13, 3)
    shroom(k, 23, 21, 3, BROWN, 4, 8, 2)


def morel(k):
    dark, tan = ramp("#4a3420"), ramp("#a98552")
    for x, z, h in ((13, 15, 8), (20, 19, 6)):
        k.box((x - 1.5, 0, z - 1.5), (3, 4, 3), skin(CREAM, k.rnd))
        comb = lambda f, u, v, a, b: dark[1] if u % 3 == 1 and v % 3 == 1 else tan[2 + (u + v) % 2]
        k.box((x - 3, 3, z - 3), (6, h, 6), comb)
        k.box((x - 2, 3 + h, z - 2), (4, 2, 4), comb)


def puffball(k):
    ball(k, 16, 0, 16, 7, ramp("#e2ddd0"), 0.85, ramp("#c5b99c")[2], 0.05)
    ball(k, 25, 0, 22, 3, ramp("#e2ddd0"), 0.9)


def berries(tones, size=1):
    def spot(s, x, y, rnd):
        s.blob(x, y, size, size, tones, rnd)
        s.dot(x - 0.6, y - 0.6, tones[4])
    return spot


def berry_bush(green, tones, w, h, size):
    return lambda k: bush_cards(k, w, h, green, berries(tones, size))


RASP, BLUE, CRAN, STRAW = ramp("#c42a4c"), ramp("#4a5fae"), ramp("#a8182c"), ramp("#dc2c2c")


def strawberry_plant(k):
    bush_cards(k, 26, 12, GREEN, berries(STRAW, 1.3))


def heap(tones, r, n, spot=None, share=0.0, cap=None):
    """A handful: n round ones in a heap."""
    def make(k):
        for i in range(n):
            top = i == n - 1 and n > 2
            t = i * math.tau / max(1, n - (n > 2))
            x, y, z = (16, 1.5 * r, 16) if top else (16 + 1.35 * r * math.cos(t), 0, 16 + 1.35 * r * math.sin(t))
            ball(k, x, y, z, r, tones, 1.0, spot, share, (0, 17 * i, 0))
            if cap:
                k.box((x - 1, y + 2 * r, z - 1), (2, 1, 2), skin(cap, k.rnd))
    return make


def prickly_pear_cactus(k):
    pad, red = ramp("#5f9148"), ramp("#c2305a")

    def paddle(x, y, z, w, h, turn):
        def paint(f, u, v, a, b):
            if f in "+z-z" and (u in (0, a - 1)) and (v in (0, b - 1)):
                return pad[1]
            return CREAM[4] if f in "+z-z" and u % 3 == 1 and v % 4 == 1 else skin(pad, k.rnd)(f, u, v, a, b)
        k.box((x - w / 2, y, z - 1.5), (w, h, 3), paint, (0, turn, 0))
    paddle(16, 0, 16, 10, 13, 20)
    paddle(11, 11, 14, 8, 10, -10)
    paddle(21, 11, 18, 8, 11, 45)
    for x, y, z in ((9, 21, 14), (13, 21, 13.5), (19.5, 22, 19), (23, 22, 16.5), (16, 13, 16)):
        k.box((x - 1, y, z - 1), (2, 3, 2), skin(red, k.rnd))


def pineapple_plant(k):
    rosette(k, 7, 15, 4, ramp("#5e9a52"), 48)
    pine(k, 8, 1)


def pine(k, foot, size):
    gold = ramp("#d89a30")
    skinned = lambda f, u, v, a, b: gold[1] if (u + v) % 4 == 0 or (u - v) % 4 == 0 else gold[3 if (u * 3 + v) % 5 else 4]
    k.box((13, foot, 13), (6, 9, 6), skinned)
    k.box((12, foot + 1, 13.5), (8, 7, 5), skinned)
    k.box((13.5, foot + 1.2, 12), (5, 7, 8), skinned)
    s = Sheet(11, 7)
    for x in range(-5, 6, 2):
        s.line(5 + x * 0.3, 6, 5 + x, 1 + abs(x) * 0.6, GREEN[2 + abs(x) % 3])
        s.line(5, 6, 5 + x * 0.5, 0, GREEN[1 + abs(x) % 3])
    for a in (30, 120):
        k.card(s, (16, foot + 9, 16), (0, a, 0))


def fruit(tones, r, squash=1.0, blush=None):
    def make(k):
        ball(k, 16, 0, 16, r, tones, squash, blush, 0.05 if blush else 0.0)
        sprig(k, 16, round(2 * r * squash), 16)
    return make


def cherries(k):
    red = ramp("#b3162a")
    ball(k, 12, 0, 16, 3, red)
    ball(k, 20, 0, 17, 3, red)
    s = Sheet(12, 8)
    s.line(2, 7, 7, 0, GREEN[1])
    s.line(10, 7, 7, 0, GREEN[1])
    s.blob(9, 1, 2.5, 1.2, GREEN, k.rnd)
    k.card(s, (16, 6, 16.5), (0, -8, 0))


def banana(k):
    tip = ramp("#6a5426")
    for n, z in enumerate((13.5, 16, 18.5)):
        p = skin(YELLOW, k.rnd)
        k.box((7, 3, z - 1.5), (6, 3, 3), p, (0, 0, -32))
        k.box((11 + n * 0.4, 1 + n * 0.3, z - 1.5), (9, 3, 3), p)
        k.box((18, 3, z - 1.5), (6, 3, 3), p, (0, 0, 32))
        k.box((6, 6, z - 1), (2, 2, 2), skin(tip, k.rnd))


ITEMS = {
    "apple": ("a red apple", 0.6, fruit(ramp("#c8302a"), 6, 0.95, ramp("#dfae3c")[2])),
    "cherries": ("two on a stalk", 0.6, cherries),
    "orange": ("an orange", 0.6, fruit(ramp("#ec8a1e"), 6, 1.0, ramp("#ec8a1e")[1])),
    "mango": ("a mango, red on one side", 0.6, fruit(ramp("#e8a838"), 5, 1.4, ramp("#cf4a34")[2])),
    "banana": ("three in a hand", 0.6, banana),
    "dates": ("a handful of brown dates", 0.6, heap(ramp("#7c4322"), 3, 5)),
    "raspberries": ("a handful of raspberries", 0.6, heap(RASP, 3, 5, RASP[4], 0.1)),
    "blueberries": ("a handful of blueberries", 0.6, heap(BLUE, 3, 5, None, 0.0, ramp("#3a3f78"))),
    "cranberries": ("a handful of cranberries", 0.6, heap(CRAN, 3, 5)),
    "strawberries": ("strawberries with their green caps", 0.6, heap(STRAW, 3, 4, YELLOW[4], 0.12, GREEN)),
    "prickly pears": ("two red fruits of a cactus", 0.6, heap(ramp("#c2305a"), 4, 2, CREAM[4], 0.07)),
    "pineapple": ("a pineapple", 0.6, lambda k: pine(k, 0, 1)),
}
GROUND = {
    "chanterelle": ("golden funnels", 0.75, chanterelle),
    "porcini": ("brown caps on fat stems", 0.75, porcini),
    "morel": ("honeycombed caps", 0.75, morel),
    "puffball": ("a white ball", 0.75, puffball),
    "raspberry bush": ("a bush hung with raspberries", None, berry_bush(GREEN, RASP, 32, 28, 1.5)),
    "blueberry bush": ("a low bush of blueberries", None, berry_bush(DEEP, BLUE, 30, 17, 1.2)),
    "cranberry bush": ("a creeping mat with red berries", None, berry_bush(ramp("#56702f"), CRAN, 28, 9, 1.2)),
    "strawberry plant": ("three-fold leaves over strawberries", None, strawberry_plant),
    "prickly pear cactus": ("green paddles with red fruit", None, prickly_pear_cactus),
    "pineapple plant": ("a pineapple in its rosette", None, pineapple_plant),
}


# --- fruit trees ------------------------------------------------------------------------------------------------------

def tinted(im, colour):
    """A painting in another colour, its light and dark kept."""
    h, l0, s = colorsys.rgb_to_hls(*(int(colour[i:i + 2], 16) / 255 for i in (1, 3, 5)))
    px = [p for p in im.get_flattened_data()]
    light = [max(p[:3]) / 255 for p in px if p[3]]
    mean = sum(light) / len(light)
    out = Image.new("RGBA", im.size)
    for i, p in enumerate(px):
        if p[3]:
            l = max(0.03, min(0.96, l0 * (0.12 + 0.88 * max(p[:3]) / 255 / mean)))
            c = colorsys.hls_to_rgb(h + (l - l0) * -0.05, l, s)
            out.putpixel((i % im.width, i // im.width), snap(tuple(v * 255 for v in c)) + (255,))
    return out


def hang(im, tones, rx, ry, n, rnd, bunch=1, twigs=False):
    """Fruit painted on each of a painting's variants (as wide as it is high), n places a variant, clear of the edges;
    `twigs`: only by a bare crown's twigs."""
    im, side = im.copy(), im.height
    s = Sheet(im.width, side)
    for v in range(im.width // side):
        left, tries = [], 0
        while len(left) < n and tries < 400:
            tries += 1
            x, y = v * side + rnd.uniform(rx + 1, side - rx - 2), rnd.uniform(ry + 1, side - ry - 2)
            wood = not twigs or y < side * 0.7 and im.getpixel((int(x), int(y - ry)))[3] > 0
            if wood and all(math.hypot(x - a, y - b) > 2.2 * max(rx, ry) + 2 * (bunch > 1) for a, b in left):
                left.append((x, y))
        for x, y in left:
            for b in range(bunch):
                if bunch == 9 and b in (0, 6, 8):  # a bunch of dates tapers
                    continue
                bx, by = (x, y) if bunch == 1 else (x + (b % 3 - 1) * rx * 1.5, y + (b // 3) * ry * 1.7 - ry
                                                      + (b % 3 == 1) * ry * (1.4 if bunch == 3 else 0.5))
                bx, by = max(v * side + rx, min((v + 1) * side - 1 - rx, bx)), max(ry, min(side - 1 - ry, by))
                # a dark rim, so it stands out of the leaves
                if not twigs:
                    s.blob(bx + 0.4, by + 0.5, rx + 0.7, ry + 0.7, [tuple(c * 0.55 for c in tones[0])] * 2)
                s.blob(bx, by, rx, ry, tones, rnd)
    for (x, y), c in s.px.items():
        im.putpixel((x, y), c + (255,))
    return im


def blossom(im, tones, share, rnd):
    im = im.copy()
    for y in range(0, im.height - 1):
        for x in range(0, im.width - 1):
            if rnd.random() < share:
                for a, b, k in ((0, 0, 4), (1, 0, 3), (0, 1, 3), (1, 1, 2)):
                    if im.getpixel((x + a, y + b))[3]:
                        im.putpixel((x + a, y + b), snap(tones[k]) + (255,))
    return im


# leaves: the painting they are made from, their colour, their seasons' (None: evergreen), the blossom in spring, the fruit:
# its tones, its half width and height in pixels, how many a face, how many in a bunch
TREES = {
    "apple": ("broadleaf", "#4f8a30", {"autumn": "#c09030", "winter": None}, ("#f3dbe0", 0.09), (ramp("#cc2e28"), 2.4, 2.4, 5, 1)),
    "cherry": ("birch", "#3f7d35", {"autumn": "#c4562a", "winter": None}, ("#f0a9c4", 0.30), (ramp("#b8142c"), 1.3, 1.4, 5, 3)),
    "orange": ("oak", "#2c6e2c", None, None, (ramp("#f08c1c"), 2.4, 2.4, 5, 1)),
    "mango": ("rubber", "#2f7034", None, None, (ramp("#eaa53a"), 1.9, 2.9, 4, 1)),
    "banana": ("palm", "#6db43c", None, None, (ramp("#f0d038"), 1.0, 3.0, 2, 6)),
    "date": ("palm", "#6f8f52", None, None, (ramp("#b06426"), 1.0, 1.5, 3, 9)),
}


def tree(name):
    base, colour, seasons, bloom, (tones, rx, ry, n, bunch) = TREES[name]
    folder = ROOT / "data/textures/hd"
    looks = {"": colour} | ({"@spring": colour} if bloom else {}) | {f"@{s}": c for s, c in (seasons or {}).items()}
    for fine in (True, False):
        d = folder if fine else folder / "far"
        shrink = 1 if fine else 4
        for look, c in looks.items():
            im = Image.open(d / f"{base} leaves{'@winter' if look == '@winter' else ''}.png").convert("RGBA")
            rnd = random.Random(zlib.crc32(f"{name}{look}{fine}".encode()))
            im = tinted(im, c) if c else im
            if look == "@spring":
                im = blossom(im, ramp(bloom[0]), bloom[1], rnd)
            im.save(d / f"{name} leaves{look}.png")
            im.save(d / f"unripe {name} leaves{look}.png")  # the same as the plain ones: they share their place on the card
            rnd = random.Random(zlib.crc32(f"{name}{fine}".encode()))
            hung = hang(im, tones, max(0.5, rx / shrink), max(0.5, ry / shrink), n if fine else 2, rnd, bunch if fine else 1, look == "@winter")
            hung.save(d / f"ripe {name} leaves{look}.png")
    # its sapling, from its base's
    b = "palm" if base == "palm" else "rubber tree" if base == "rubber" else base
    im = Image.open(ROOT / f"data/models/{b} sapling.png").convert("RGBA")
    out = Image.new("RGBA", im.size)
    leaf = tinted(im, colour)
    for y in range(im.height):
        for x in range(im.width):
            p = im.getpixel((x, y))
            out.putpixel((x, y), leaf.getpixel((x, y)) if p[3] and p[1] > p[0] else p)
    full = f"{name} {'plant' if name == 'banana' else 'palm' if name == 'date' else 'tree'} sapling"
    out.save(ROOT / f"data/models/{full}.png")
    text = (ROOT / f"data/models/{b} sapling.toml").read_text(encoding="utf-8")
    body = text[text.index("colours"):]
    (ROOT / f"data/models/{full}.toml").write_text(f"# A draft {full} (listed in data/drafts.txt), painted by tools/paint_plants.py after the {b}'s.\n{body}", encoding="utf-8", newline="\n")
    draft(f"data/models/{full}.toml")
    draft(f"data/textures/hd/{name} leaves.png")


if __name__ == "__main__":
    kits = {n: (w, None, f) for n, (w, f) in FLOWERS.items()} | ITEMS | GROUND
    for n in sys.argv[1:] or [*kits, *(f"{t} leaves" for t in TREES)]:
        if n.removesuffix(" leaves") in TREES and n not in kits:
            tree(n.removesuffix(" leaves"))
        else:
            what, item, make = kits[n]
            k = Kit(n, what, item)
            make(k)
            k.write()
        print(n)
