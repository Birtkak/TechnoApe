"""The three worn packs' models (basket, hide pack, frame pack): painted boxes at 32 px a metre from
`data/palette.toml`'s ramps only, and their paintings, in `data/models/` (engine::models). They replace the
first drafts of 2026-11-26 (tools/paint_clutter.py `carried`): a tapering woven basket with a coiled lid and a
carry handle; a hide backpack laced up the front with a stitched flap, bronze buckles, side pockets and a
bedroll; a sawn frame with a shelf, a cross-lashed load, a bedroll, a hanging sack and a hook.

    python -I tools/paint_packs.py
"""
import hashlib
import tomllib
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "data"
OUT = DATA / "models"
OUT.mkdir(parents=True, exist_ok=True)


def palette():
    with open(DATA / "palette.toml", "rb") as f:
        doc = tomllib.load(f)
    return {r["name"]: tuple(int(r["rgb"][i:i + 2], 16) for i in (1, 3, 5)) + (255,) for r in doc["colour"]}


PAL = palette()


def rgb(name):
    return PAL[name]


def R(base, t):
    """Tone t (0 dark .. 7 light) of a rich ramp `base` (`base r1`..`base r8` in the palette)."""
    i = min(7, max(0, int(round(t))))
    return f"{base} r{i + 1}"


def rnd(*k):
    return int.from_bytes(hashlib.blake2b(repr(k).encode(), digest_size=4).digest(), "little") / 2**32


class Model:
    """Boxes laid out in one painting, shelf by shelf (as tools/paint_clutter.py)."""

    def __init__(self, name, w=96):
        self.name, self.w = name, w
        self.boxes, self.cells = [], {}
        self.x = self.y = self.row = 0

    def box(self, at, size, paint, turn=(0, 0, 0)):
        sx, sy, sz = size
        nw, nh = 2 * (sx + sz), sz + sy
        if self.x + nw > self.w:
            self.x, self.y, self.row = 0, self.y + self.row, 0
        u, v = self.x, self.y
        self.x += nw
        self.row = max(self.row, nh)
        self.boxes.append((at, size, turn, (u, v)))
        rects = [(u + sz + sx, v + sz, sz, sy, "side"), (u, v + sz, sz, sy, "side"),
                 (u + sz, v, sx, sz, "top"), (u + sz + sx, v, sx, sz, "bottom"),
                 (u + sz, v + sz, sx, sy, "side"), (u + 2 * sz + sx, v + sz, sx, sy, "side")]
        for (x0, y0, w, h, face) in rects:
            for y in range(h):
                for x in range(w):
                    c = paint(face, x, y, w, h)
                    if c:
                        self.cells[(x0 + x, y0 + y)] = rgb(c)

    def write(self, colours, note, item=None):
        h = max(1, self.y + self.row)
        img = Image.new("RGBA", (self.w, h), (0, 0, 0, 0))
        for (x, y), c in self.cells.items():
            img.putpixel((x, y), c)
        img.save(OUT / f"{self.name}.png")
        lines = [f"# {note}", "# Painted boxes at 32 px a metre from the palette's ramps; made by tools/paint_packs.py.", f'colours = ["{colours}"]']
        if item:
            lines.append(f"item = {item}")
        lines += ["", "[[part]]", 'name = "body"', "box = [1, 1, 1]", 'voxels = "."']
        for at, size, turn, uv in self.boxes:
            lines += ["", "[[part.boxes]]", f"at = [{', '.join(str(float(a)) for a in at)}]",
                      f"size = [{', '.join(map(str, size))}]"]
            if any(turn):
                lines.append(f"turn = [{', '.join(str(float(t)) for t in turn)}]")
            lines.append(f"uv = [{uv[0]}, {uv[1]}]")
        (OUT / f"{self.name}.toml").write_text("\n".join(lines) + "\n", encoding="utf-8")
        print(f"wrote {OUT / self.name}.toml and .png ({self.w} x {h})")


# --- the paints ---------------------------------------------------------------------------------------------------
# (the game shades a face by which way it looks, 0.75..1; the painting carries the form: a dark bevel at a box's
# edges, the light at the top, each material a clear value apart)

def leather(seed, base="leather", tone=3.4, bevel=1.4, stitch=0):
    """Hide: a soft grain, a fold's shadow, a lit top edge, a dark bevel all round (so boxes read apart), and
    `stitch`: a dashed seam one pixel in."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 1.0 + (rnd(seed, "m", x // 3, y // 3) - 0.5) * 0.9
        if face == "bottom":
            return R(base, 1.2 + n * 0.3)
        if face == "top":
            t = tone + 2.2 + n
        else:
            t = tone + 1.8 * (1 - y / max(1, h - 1)) - 0.5 + n
            if x == 0 or x == w - 1 or y == 0:
                t -= bevel
            elif y == h - 1:
                t -= 0.8
        r = rnd(seed, "s", x, y)
        if r > 0.97:
            t += 1.4
        elif r < 0.015:
            t -= 1.5
        if stitch and face != "bottom" and w > 5 and h > 5:
            on = x == 1 or x == w - 2 or y == 1 or y == h - 2
            if on and (x + y) % 2 == 0:
                return R(base, 1.0)
        return R(base, t)
    return p


def hide_panel(seed, tone=3.4):
    """A hide panel: `leather`, and up its middle a laced seam (a dark line crossed by a pale lace)."""
    base = leather(seed, tone=tone)

    def p(face, x, y, w, h):
        c = base(face, x, y, w, h)
        if face == "side" and w >= 8 and x == w // 2:
            return R("leather", 1.3)
        if face == "side" and w >= 8 and x == w // 2 - 1 and y % 3 == 1:
            return R("cord", 4.2)
        return c
    return p


def strap(seed, base="leather"):
    """A strap: dark hide, a lit ridge down one side, a hole punched near the end."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.8
        if face in ("top", "bottom"):
            return R(base, 2.3 + n)
        t = 2.6 + (1.9 if x == 0 else 0.0) - (0.9 if x == w - 1 else 0.0) + n
        if x == w // 2 and y in (h - 2, h - 1):
            return R(base, 0.8)
        return R(base, t)
    return p


def buckle(seed):
    """A cast bronze buckle: a bright frame, the pin across the middle, a darker eye."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.6
        if face in ("top", "bottom"):
            return R("copper nugget", 3.2 + n)
        if x in (0, w - 1) or y in (0, h - 1):
            return R("copper nugget", 5.8 + n)
        if x == w // 2:
            return R("copper nugget", 2.4 + n)
        return R("copper nugget", 4.2 + n)
    return p


def wicker(seed, lid=False, lift=1.2):
    """Woven reed: horizontal canes two pixels deep with a seam between, a vertical binder every eight, the shadow
    under each cane and over each binder, `lift` tones up (bugs/2026-12-12_09-13-52: brighter); a lid's top coils in rings about its middle."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x // 2, y // 4) - 0.5) * 0.35
        if face == "bottom":
            return R("reed", 1.2 + n * 0.3)
        if lid and face == "top":
            ring = min(x, y, w - 1 - x, h - 1 - y)
            return R("reed", (5.6 if ring % 2 == 0 else 3.4) + lift + n)
        t = 5.1 if ((x + y) // 2) % 2 == 0 else 2.9
        if (x + y) % 8 == 3:
            t -= 1.4
        if x % 5 == 2:
            t -= 0.7
        if face == "top":
            t += 0.6
        return R("reed", t + n)
    return p


def rim(seed):
    """A basket's bound rim: cord wound round the reed, lit on top, a dark shadow under it."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.5
        if face == "bottom":
            return R("cord", 1.1)
        if face == "top":
            return R("cord", 6.0 + n)
        t = 4.6 + 1.0 * (1 - y / max(1, h - 1)) + n
        if (x + y) % 3 == 0:
            t -= 1.0
        return R("cord", t)
    return p


def cord(seed, horizontal=False):
    """Plant cord wound round: turns slanting across (or round a roll), a dark line between."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.6
        if face in ("top", "bottom") and not horizontal:
            return R("cord", 3.2 + n)
        if horizontal:
            b = (y // 2) % 2
            t = (4.9 if b else 3.3) - (0.7 if y % 2 else 0)
        else:
            b = (x + y * 2) % 3
            t = 2.2 if b == 0 else 4.7 + 0.5 * (b == 1)
        return R("cord", t + n)
    return p


def roll(seed):
    """A bedroll: cords wound along it, each two pixels with a dark seam, the ends lit."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x, y) - 0.5) * 0.6
        if face == "top":
            return R("cord", 4.7 + n)
        if face == "bottom":
            return R("cord", 1.5 + n * 0.3)
        b = (y // 2) % 2
        t = 5.0 if b else 3.2
        if y % 2 == 1:
            t -= 0.7
        if x == 0:
            t += 0.6
        elif x == w - 1:
            t -= 0.8
        return R("cord", t + n)
    return p


def wood(seed, base="bench wood"):
    """A sawn frame: grain in streaks along it, lit down one side, a knot now and then."""
    def p(face, x, y, w, h):
        n = (rnd(seed, face, x // 3, y) - 0.5) * 1.0 + (rnd(seed, face, x, y) - 0.5) * 0.4
        if face == "bottom":
            return R(base, 1.6 + n * 0.3)
        if face == "top":
            return R(base, 5.6 + n)
        t = 4.6 + (1.2 if x == 0 else 0.0) - (1.0 if x == w - 1 else 0.0) + n
        if w > 6 and rnd(seed, "knot", x // 3, y // 3) > 0.97:
            t -= 1.3
        return R(base, t)
    return p


# --- the three packs ----------------------------------------------------------------------------------------------

def basket():
    """A gathering basket: a tapering woven body, a bound rim and a coiled lid, a carry handle with a wooden
    grip, a cord tie and two shoulder cords."""
    m = Model("basket", w=96)
    m.box((9, 0, 12), (14, 5, 8), wicker("basket foot"))
    m.box((8, 5, 11), (16, 6, 10), wicker("basket belly"))
    m.box((9, 11, 12), (14, 3, 8), wicker("basket shoulder"))
    m.box((7, 14, 10), (18, 2, 12), rim("basket rim"))
    m.box((8, 16, 11), (16, 2, 10), wicker("basket lid", lid=True))
    m.box((14, 18, 15), (4, 1, 3), wood("basket knob"))
    m.box((15, 15, 21.5), (2, 3, 1), cord("basket tie"))
    m.box((14, 14, 22.5), (4, 1, 1), wood("basket toggle"))
    for k, x in enumerate([9, 21]):
        m.box((x, 18, 15), (2, 6, 1), wicker(("basket handle", k)))
    m.box((11, 23, 15), (10, 2, 1), cord("basket grip", horizontal=True))
    for k, x in enumerate([11, 20]):
        m.box((x, 2, 10.5), (1, 13, 1), cord(("basket back cord", k)))
    m.write("savanna grass", "A gathering basket: woven body, bound rim, coiled lid, a handle with a grip and shoulder cords", item=0.62)


def hide_pack():
    """A hide backpack: a barrel body laced up its middle, a wide stitched flap with two straps and bronze
    buckles, side pockets, a bedroll lashed on top, a handle above it and shoulder straps behind."""
    m = Model("hide pack", w=96)
    m.box((9, 1, 12), (14, 13, 8), hide_panel("pack body", tone=3.5))
    m.box((8, 0, 11), (16, 2, 10), leather("pack bottom", tone=2.4, bevel=1.8))
    m.box((8, 14, 11), (16, 2, 10), leather("pack lid", tone=4.0, bevel=1.0))
    m.box((9, 9, 20), (14, 5, 1), leather("pack flap", tone=5.0, bevel=1.5))
    for k, x in enumerate([12, 19]):
        m.box((x, 4, 21), (2, 11, 1), strap(("pack strap", k)))
        m.box((x - 1, 3, 22), (3, 2, 1), buckle(("pack buckle", k)))
    for k, x in [(0, 7), (1, 23)]:
        m.box((x, 2, 13), (2, 6, 6), leather(("pack pocket", k), tone=4.3, bevel=1.2))
        m.box((x, 8, 13), (2, 1, 6), leather(("pack pocket flap", k), tone=3.2))
    m.box((7, 16, 12), (18, 4, 8), roll("pack bedroll"))
    for k, x in enumerate([12, 19]):
        m.box((x, 16, 20), (1, 4, 1), cord(("pack roll tie", k)))
    for k, x in enumerate([11, 19]):
        m.box((x, 2, 10.5), (2, 13, 1), strap(("pack back strap", k)))
    m.write("mud", "A hide backpack: barrel body laced up the middle, a stitched flap with two bronze buckles, side pockets, a bedroll and a handle on top", item=0.72)


def frame_pack():
    """A frame pack: a sawn frame with a shelf, a hide load cross-lashed, a bedroll under the top bar, a hanging
    sack and a bronze hook."""
    m = Model("frame pack", w=96)
    for k, x in enumerate([7, 23]):
        m.box((x, 0, 13), (2, 30, 2), wood(("frame post", k)))
    m.box((9, 28, 13), (14, 2, 2), wood("frame top bar"))
    m.box((9, 2, 13), (14, 2, 2), wood("frame bottom bar"))
    m.box((4, 1, 10), (24, 1, 10), wood("frame shelf"))
    m.box((10, 5, 13), (12, 19, 8), leather("frame load", tone=3.7, bevel=1.1))
    for k, (turn, z) in enumerate([(38, 21.0), (-38, 21.6)]):
        m.box((16, 5, z), (1, 20, 1), cord(("frame cross lash", k), horizontal=False), turn=(0, 0, turn))
    m.box((10, 7, 21.2), (12, 1, 1), cord("frame lash low"))
    m.box((10, 21, 21.2), (12, 1, 1), cord("frame lash high"))
    m.box((9, 24, 11), (14, 4, 6), roll("frame bedroll"))
    for k, x in enumerate([11, 21]):
        m.box((x, 23.5, 10.6), (1, 5, 1), cord(("frame bedroll tie", k)))
    m.box((25, 0, 12), (4, 4, 6), leather("frame sack", tone=2.8, bevel=1.6))
    m.box((26, 4, 13), (1, 2, 1), cord("frame sack tie"))
    m.box((7, 18, 15), (1, 2, 1), buckle("frame hook"))
    m.write("log", "A frame pack: sawn frame and shelf, a hide load cross-lashed, a bedroll, a hanging sack, a hook", item=0.9)


if __name__ == "__main__":
    basket()
    hide_pack()
    frame_pack()
    print("done")

