"""Paints the skins of the ships: hull plates, heat shield tiles and noses (data/textures and data/models pictures, palette colours only).

    python tools/ship-paint.py        # paints every one below over the picture that is there; the models' boxes stay as they are

Same names, same pictures: the noise is seeded by the name. The models are painted in plates and lines, not by the pixel: a model is drawn as one
quad for each patch of a colour.
"""
import pathlib, random, tomllib, zlib
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
C = {c["name"]: tuple(int(c["rgb"][i:i + 2], 16) for i in (1, 3, 5)) + (255,) for c in tomllib.loads((ROOT / "data/palette.toml").read_text(encoding="utf-8"))["colour"]}
# the plates, light to dark, the seams between them, the bolts; the tiles and their joints; the livery's stripe
WHITE = [C[n] for n in ("glint r7", "glint r6", "glint r5", "glint r4", "glint r3")]
SEAM, BOLT = C["boiler casing light"], C["boiler casing lit"]
TILES = [C[n] for n in ("steel r2", "ash dark", "silicon r3", "coal lump r4", "steel r3")]
JOINT, BLACK = C["coal lump r3"], C["coal lump r2"]
STRIPE = [C[n] for n in ("fire", "fire shade", "fire dark")]


class Skin:
    """A picture painted in a corner of it."""

    def __init__(self, im, u=0, v=0, w=None, h=None):
        self.px, self.u, self.v, self.w, self.h = im.load(), u, v, w or im.width, h or im.height

    def set(self, x, y, c):
        if 0 <= x < self.w and 0 <= y < self.h:
            self.px[self.u + x, self.v + y] = c

    def rect(self, x, y, w, h, c):
        for b in range(y, y + h):
            for a in range(x, x + w):
                self.set(a, b, c)


def plate(s, rnd, grain, x0=0, y0=0):
    """Hull plates a metre wide and high, each of two: a long one over two short ones, a seam between, and with `grain` the scratches and the soot of use."""
    s.rect(0, 0, s.w, s.h, WHITE[1])
    for by in range(-1, s.h // 32 + 1):
        for bx in range(-1, s.w // 32 + 2):
            x, y = bx * 32 - x0, by * 32 - y0
            s.rect(x, y + 20, 32, 12, WHITE[2])
            s.rect(x, y + 19, 32, 1, SEAM)
            s.rect(x, y + 20, 32, 1, WHITE[0])
            s.rect(x + 15, y + 20, 1, 12, SEAM)
            s.rect(x + 16, y + 21, 1, 11, WHITE[0])
            for k in (6, 25):
                s.set(x + k, y + 16, BOLT)
                s.set(x + k, y + 23, BOLT)
    if not grain:
        return
    for _ in range(s.w * s.h // 26):
        x, y, n = rnd.randrange(s.w), rnd.randrange(s.h), rnd.choice((1, 2, 2, 3))
        for a in range(n):
            if 0 <= x + a < s.w and s.px[s.u + x + a, s.v + y] in WHITE[1:3]:
                s.set(x + a, y, WHITE[min(WHITE.index(s.px[s.u + x + a, s.v + y]) + rnd.choice((1, 1, 1, 2)), 4)])
    # soot that ran down from a seam
    for x in rnd.sample(range(5, 27), 6):
        for y in range(rnd.randrange(3, 9)):
            if s.px[s.u + x, s.v + 21 + y] in WHITE:
                s.set(x, 21 + y, WHITE[3 if y < 3 else 2])


def tiles(s, rnd, x0=0, y0=0):
    """Heat shield tiles, eight to the metre in rows that stand half a tile apart, no two quite alike."""
    s.rect(0, 0, s.w, s.h, JOINT)
    own = {}
    for y in range(s.h):
        for x in range(s.w):
            r = (y + y0) // 8
            a = x + x0 + (r % 2) * 4
            if (y + y0) % 8 == 7 or a % 8 == 7:
                continue
            # (the pattern comes back every metre)
            k = (r % 4, a // 8 % 4)
            if k not in own:
                own[k] = rnd.choice((0, 0, 1, 2, 2, 3, 4))
            s.set(x, y, TILES[own[k]])


def block(name, paint):
    """A cube's face: its frame stays (a joined side has none, `rim` in data/blocks.toml), what is in it is painted."""
    p = ROOT / f"data/textures/{name}.png"
    im = Image.open(p).convert("RGBA")
    old = im.copy()
    paint(Skin(im), random.Random(zlib.crc32(name.encode())))
    for x in range(32):
        for y in range(32):
            if x in (0, 31) or y in (0, 31):
                im.putpixel((x, y), old.getpixel((x, y)))
    im.save(p)


def model(name, paint):
    """A model's picture: `paint(im, boxes)`."""
    p = ROOT / f"data/models/{name}"
    im = Image.open(f"{p}.png").convert("RGBA")
    paint(im, [b for t in tomllib.loads(pathlib.Path(f"{p}.toml").read_text(encoding="utf-8"))["part"] for b in t["boxes"]], random.Random(zlib.crc32(name.encode())))
    im.save(f"{p}.png")


def sides(im, b):
    """The faces of a box in its net: name -> its corner of the picture."""
    (u, v), (sx, sy, sz) = b["uv"], b["size"]
    at = {"+x": (sz + sx, sz, sz, sy), "-x": (0, sz, sz, sy), "+y": (sz, 0, sx, sz), "-y": (sz + sx, 0, sx, sz), "+z": (sz, sz, sx, sy), "-z": (2 * sz + sx, sz, sx, sy)}
    return {k: Skin(im, u + a, v + c, w, h) for k, (a, c, w, h) in at.items()}


def slant(paint, faces):
    """A cut hull block: its slanting plate is its last box, painted as the cubes beside it."""

    def draw(im, boxes, rnd):
        s = sides(im, boxes[-1])
        for k in faces:
            # (the plate is longer than the block it slants through: its middle lies on the block's)
            paint(s[k], rnd, (32 - s[k].w) // 2, (32 - s[k].h) // 2)

    return draw


def nose(long, tip, stripe):
    """A ship's nose, ring on ring: white plates in courses, a stripe low on it, and a tip under heat shield tiles. `long`: its height; `tip`: how far
    down the tiles reach; `stripe`: where its stripe starts and how high it is; all pixels, 32 a metre."""

    def draw(im, boxes, rnd):
        done = set()
        for b in boxes:
            if tuple(b["uv"]) in done:
                continue
            done.add(tuple(b["uv"]))
            foot = round(b["at"][1])
            for s in sides(im, b).values():
                if s.h != b["size"][1]:
                    s.rect(0, 0, s.w, s.h, BLACK if foot > long - tip else WHITE[2])
                    continue
                mid = s.w / 2
                for y in range(s.h):
                    # how high this row is
                    h = foot + s.h - 1 - y
                    if h >= long - tip:
                        for x in range(s.w):
                            r = (long - h) // 8
                            a = int(x - mid) + 400 + r % 2 * 4
                            s.set(x, y, JOINT if (long - h) % 8 == 7 or a % 8 == 7 else TILES[(r * 7 + a // 8 * 3) % 5 if (r * 7 + a // 8 * 3) % 5 != 4 or r % 3 else 1])
                        continue
                    if stripe[0] <= h < stripe[0] + stripe[1]:
                        e = h - stripe[0]
                        s.rect(0, y, s.w, 1, STRIPE[2] if e == 0 else STRIPE[1] if e < stripe[1] // 3 else STRIPE[0])
                        continue
                    course = h // 24
                    s.rect(0, y, s.w, 1, SEAM if h % 24 == 0 else WHITE[0] if h % 24 == 23 else WHITE[1 + course % 2])
                    if h % 24:
                        # (upright seams that run together towards the tip; the edges of a side a shade darker)
                        for q in (-0.5, 0.5) if course % 2 else (-1.0, 0.0, 1.0):
                            x = int(mid + q * mid * 0.62)
                            s.set(x, y, SEAM)
                            s.set(x + 1, y, WHITE[0])
                        if h % 24 in (3, 20):
                            for q in (-0.75, -0.25, 0.25, 0.75):
                                s.set(int(mid + q * mid * 0.62), y, BOLT)
                if h >= long - tip - 2 and foot < long - tip:
                    s.rect(0, 0, s.w, 1, SEAM)

    return draw


if __name__ == "__main__":
    block("ship hull", lambda s, r: plate(s, r, True))
    block("dark ship hull", tiles)
    model("ship hull edge", slant(lambda s, r, x, y: plate(s, r, False, x, y), ("+z", "-z")))
    model("dark ship hull edge", slant(tiles, ("+z", "-z")))
    for name in ("ship hull slope", "ship hull overhang"):
        model(name, slant(lambda s, r, x, y: plate(s, r, False, x, y), ("+y", "-y")))
    for name, long, tip, stripe in (("ship nose", 0, 40, (12, 12)), ("large ship nose", 0, 64, (24, 20))):
        boxes = [b for t in tomllib.loads((ROOT / f"data/models/{name}.toml").read_text(encoding="utf-8"))["part"] for b in t["boxes"]]
        top = round(max(b["at"][1] + b["size"][1] for b in boxes))
        model(name, nose(top, tip, stripe))
