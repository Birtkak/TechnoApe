"""Draws the decoration of each age (data/models/*.toml and .png, data/textures/*.png): the camp, the steam works, the electric works, the
computer room and the space base each have a look of their own, made of what that age gives (docs/decisions/items-and-crafting.md, "Decoration by age").

    python tools/decor-models.py [name ...]      # draws them, adds them to data/drafts.txt; no name: every one below

Built with box-models.py's `Kit`: 32 pixels a metre, the front is -z, what hangs on a wall has it at +z. The part named "glow" is drawn by its own
light. Same names, same pictures: the noise is seeded by the name.
"""
import importlib.util, math, pathlib, random, sys, zlib
from PIL import Image

spec = importlib.util.spec_from_file_location("box_models", pathlib.Path(__file__).with_name("box-models.py"))
box = importlib.util.module_from_spec(spec)
spec.loader.exec_module(box)
Face, ball = box.Face, box.ball


class Kit(box.Kit):
    """A kit whose sizes may be reckoned: a box is whole pixels."""

    def box(self, at, size, *a, **marks):
        super().box(at, tuple(max(1, round(v)) for v in size), *a, **marks)


IRON, STEEL, DARK, COPPER, BRONZE = box.IRON, box.STEEL, box.DARK, box.COPPER, "bronze rich"
WOOD, CORD, HIDE, CLAY, STONE = "oak wood rich", "cord rich", "leather rich", "terracotta rich", "pebble rich"
WHITE, TIN, FOIL, CHIP = "alumina rich", "tin rich", "gold nugget rich", "chip rich"


# --- What a face is painted with.

def grain(ramp, i, across=False):
    """Wood: streaks along its length (`across`: up and down)."""
    def paint(f):
        n, m = (f.w, f.h) if across else (f.h, f.w)
        for a in range(n):
            k, left = i, 0
            for b in range(m):
                if left <= 0:
                    k, left = i + f.rnd.choice((-1, -1, 0, 0, 0, 1)), f.rnd.randrange(3, 10)
                left -= 1
                f.set(*((a, b) if across else (b, a)), ramp, k)
    return paint


def rings(f):
    """A log's sawn end."""
    c, d = f.w / 2, f.h / 2
    for y in range(f.h):
        for x in range(f.w):
            r = max(abs(x + 0.5 - c), abs(y + 0.5 - d))
            f.set(x, y, "log bark rich" if r > min(c, d) - 1 else WOOD, 1 if r > min(c, d) - 1 else 3 + int(r * 0.9) % 2)


def bark(f):
    grain("log bark rich", 2)(f)


def pelt(ramp, i, edge=0):
    """A hide: soft blots, a paler middle, its edge `edge` pixels ragged."""
    def paint(f):
        rnd = f.rnd
        blots = [(rnd.random() * f.w, rnd.random() * f.h, rnd.uniform(2, 6), rnd.choice((-1, 1))) for _ in range(max(2, f.w * f.h // 70))]
        for y in range(f.h):
            for x in range(f.w):
                v = sum(s for a, b, r, s in blots if (x - a) ** 2 + (y - b) ** 2 < r * r)
                f.set(x, y, ramp, i + max(-1, min(1, v)) + (rnd.random() < 0.12) - (rnd.random() < 0.12))
                if edge and min(x, y, f.w - 1 - x, f.h - 1 - y) < edge and rnd.random() < 0.45:
                    f.px[y][x] = None
    return paint


def clear(f):
    f.px = [[None] * f.w for _ in range(f.h)]


def only(*sides):
    """No paint on any side but these."""
    return {s: clear for s in ("front", "back", "left", "right", "top", "foot") if s not in sides}


def bands(*rows):
    """Whole rows of a face in another colour: (from the top, how many, ramp, shade)."""
    return lambda f: [f.rect(0, y, f.w, n, r, i) for y, n, r, i in rows]


def even(ramp, i):
    """One colour, no wear: what glows, enamel."""
    return lambda f: f.rect(0, 0, f.w, f.h, ramp, i)


def edged(ramp, i, rim, j):
    """An even face with a rim."""
    return lambda f: (f.rect(0, 0, f.w, f.h, rim, j), f.rect(1, 1, f.w - 2, f.h - 2, ramp, i))


def round_(inner, rim=None, t=1.2):
    """A round face, nothing in its corners. `inner(x, y, r)`: the ramp and shade at a place from its middle; `rim`: of its edge."""
    def paint(f):
        c, d = f.w / 2, f.h / 2
        for y in range(f.h):
            for x in range(f.w):
                r = math.hypot(x + 0.5 - c, y + 0.5 - d)
                f.px[y][x] = None
                if r < c:
                    f.set(x, y, *(rim if rim and r > c - t else inner(x + 0.5 - c, y + 0.5 - d, r)))
    return paint


def mesh(ramp, i, step=4):
    """Wire crossed both ways aslant, the holes open."""
    def paint(f):
        for y in range(f.h):
            for x in range(f.w):
                f.px[y][x] = None
                if (x + y) % step == 0 or (x - y) % step == 0:
                    f.set(x, y, ramp, i + ((x + y) % step == 0))
    return paint


def lid(k, at, wide, paint, away=False, up=True):
    """One round painting on a drum's end, `at` its middle: a drum's own slabs would each show a strip of it. Lying (`up`), or upright towards
    the front (`away`: both ways)."""
    if up:
        k.box((at[0] - wide / 2, at[1], at[2] - wide / 2), (wide, 1, wide), DARK, 3, top=paint, **only("top"))
    else:
        k.box((at[0] - wide / 2, at[1] - wide / 2, at[2]), (wide, wide, 1), DARK, 3, front=paint, **{"back": paint if away else clear}, **{s: clear for s in ("left", "right", "top", "foot")})


def spokes(ramp, i, hub, j, n=6, rim=1.6):
    """A wheel: its rim, `n` spokes, its hub, open between."""
    def paint(f):
        clear(f)
        c = f.w / 2
        for y in range(f.h):
            for x in range(f.w):
                u, v = x + 0.5 - c, y + 0.5 - c
                r = math.hypot(u, v)
                a = math.atan2(v, u) % (math.tau / n)
                if c - rim < r < c or r < c and r * min(math.sin(a), math.sin(math.tau / n - a)) < 0.75:
                    f.set(x, y, ramp, i + (v < 0))
                if r < c * 0.22 + 0.6:
                    f.set(x, y, hub, j)
    return paint


# --- Parts, their moving and their effects.

def glows(k):
    k.part = "glow"


def body(k):
    k.part = "body"


def clip(k, name, length, keys, state="placed", effects=()):
    """A looping clip a state plays. `keys`: (part, second, {"turn": .., "move": ..}, ease)."""
    rows = [f'  {{ part = "{p}", t = {t:.3f}' + "".join(f", {a} = {[round(float(v), 3) for v in b]}" for a, b in how.items()) + (f', ease = "{e[0]}"' if e else "") + " }," for p, t, how, *e in keys]
    k.tail += f'\n[[clip]]\nname = "{name}"\nlength = {float(length)}\nloop = true\nkey = [\n' + "\n".join(rows) + "\n]\n"
    state_(k, state, name, effects)


# what is heard a few steps off (rows of data/sounds.toml, made by tools/machine-sounds.py)
HEARD = {"tesla coil": "coil.zap", "turning gears": "gears.turn", "orrery": "gears.turn", "small beam engine": "engine.toy", "puffing pipes": "pipe.hiss", "desk fan": "fan.desk", "server rack": "rack.hum", "standing torch": "torch.burn"}


def state_(k, state, clip=None, effects=()):
    points = "".join(f'\n[[point]]\nname = "at {n}"\npart = "body"\nat = {[round(v / 4, 3) for v in at]}\n' for n, (_, at) in enumerate(effects))
    k.tail = points + k.tail + f'\n[[state]]\nname = "{state}"\n' + (f'clip = "{clip}"\n' if clip else "")
    if effects:
        k.tail += "effects = [" + ", ".join(f'{{ effect = "{e}", point = "at {n}" }}' for n, (e, _) in enumerate(effects)) + "]\n"
    if k.name in HEARD:
        k.tail += f'sound = "{HEARD[k.name]}"\n'


def round_and_round(part, axis, seconds, turns=1, way=1):
    """The keys that turn a part round `turns` times in a clip of `seconds`."""
    n = 4 * turns
    return [(part, seconds * q / n, {"turn": [way * 90.0 * q if a == axis else 0.0 for a in range(3)]}) for q in range(n + 1)]


def cog(k, at, r, wide, ramp, i, teeth=8, axis="z"):
    """A gear on `axis`: a drum, a hub, teeth round it."""
    a = "xyz".index(axis)
    k.drum(at, (wide, 2 * r), axis, ramp, i, 4)
    hub = list(at)
    hub[a] -= 0.7
    k.drum(hub, (wide + 1, max(4, round(r * 0.7))), axis, DARK, 3, 2)
    for q in range(teeth):
        t = 360 * q / teeth
        u, v = math.cos(math.radians(t)) * (r + 0.6), math.sin(math.radians(t)) * (r + 0.6)
        if axis == "z":
            k.box((at[0] + u - 1.5, at[1] + v - 1.48 + 0.03 * q, at[2] + 0.2), (3, 3, wide), ramp, i + 1, turn=(0.0, 0.0, t))
        else:
            k.box((at[0] + u - 1.5, at[1] + 0.2, at[2] + v - 1.5), (3, wide, 3), ramp, i + 1, turn=(0.0, -t, 0.0))


def fence(k, post, run):
    """A post, and `run(x, width)` from it to each side a neighbour stands on (as the game joins a fence, ADR 0419)."""
    post(k)
    for side in ("link+x", "link-x", "link+z", "link-z"):
        k.part = side
        n = len(k.boxes)
        run(k)
        # (drawn along +x from the post; turned about the cell's middle for the others)
        for j in range(n, len(k.boxes)):
            (x, y, z), (sx, sy, sz), t, net = k.boxes[j]
            assert not t, "a fence's run has no turned boxes"
            if side == "link-x":
                x = 32 - x - sx
            elif side[-1] == "z":
                net = swap(net, sx, sy, sz)
                x, z, sx, sz = z, x, sz, sx
                if side == "link-z":
                    z = 32 - z - sz
            k.boxes[j] = ([x, y, z], (sx, sy, sz), None, net)
    body(k)


def swap(net, sx, sy, sz):
    """A box's painting with its x and z sides changed over."""
    out = Image.new("RGBA", (net.width, sx + sy), (0, 0, 0, 0))
    side = lambda u, w: net.crop((u, sz, u + w, sz + sy))
    left, back, right, front = side(0, sz), side(sz, sx), side(sz + sx, sz), side(2 * sz + sx, sx)
    out.paste(back, (0, sx))
    out.paste(right, (sx, sx))
    out.paste(front, (sx + sz, sx))
    out.paste(left, (2 * sx + sz, sx))
    top, foot = net.crop((sz, 0, sz + sx, sz)), net.crop((sz + sx, 0, sz + 2 * sx, sz))
    out.paste(top.transpose(Image.Transpose.TRANSPOSE), (sx, 0))
    out.paste(foot.transpose(Image.Transpose.TRANSPOSE), (sx + sz, 0))
    return out


# --- The camp: what the first fire and the first knife give. Split wood, hide, clay and loose stones.

def log_seat(k):
    for x in (5, 22):
        k.box((x, 0, 9), (5, 5, 14), STONE, 3, turn=(0, 8 if x < 10 else -11, 0))
    k.box((1.04, 3, 11), (30, 3, 10), "log bark rich", 1, side=bark, foot=bark, left=rings, right=rings)
    k.box((1, 4.6, 9), (30, 5, 14), "log bark rich", 2, side=bark, foot=bark, left=rings, right=rings)
    k.box((1.02, 9, 8), (30, 4, 16), "log bark rich", 3, side=bark, top=grain(WOOD, 4), left=rings, right=rings)


def stone_table(k):
    for x, z, h, w, t in ((5, 6, 12, 7, 9), (20, 18, 12, 7, -14), (19, 6, 11, 6, 20), (6, 19, 12, 6, 32)):
        k.box((x, 0, z), (w, h, w), STONE, 3, turn=(0, t, 0))
        k.box((x + 1, h - 1, z + 0.6), (w - 1, 5, w - 2), STONE, 4, turn=(0, t + 28, 0))
    k.box((1, 16, 3), (30, 4, 26), "slate", 2, every=lambda f: f.metal("slate", 2))
    k.box((3, 15.4, 1), (25, 4, 30), "slate", 2, every=lambda f: f.metal("slate", 3))
    # a bowl of berries and a flint knife left on it
    k.drum((22, 20, 11), (3, 8), "y", CLAY, 3, 3)
    lid(k, (22, 22.3, 11), 8, round_(lambda x, y, r: ("berry rich", 3 + (int(x * 3 + y * 5) % 3 == 0)), (CLAY, 5)))
    k.box((6, 20, 16), (8, 1, 2), "flint rich", 4, turn=(0, 24, 0))
    k.box((13, 20.05, 13.4), (5, 1, 2), WOOD, 2, turn=(0, 24, 0))


def standing_torch(k):
    for q in range(3):
        k.box((14.5 + 5 * math.cos(q * 2.09), 0, 14.5 + 5 * math.sin(q * 2.09)), (3, 4, 3), STONE, 3 + q % 2, turn=(0, 40 * q, 0))
    k.box((14.5, 0, 14.5), (3, 25, 3), WOOD, 2, side=grain("log bark rich", 3, True))
    for q in range(3):
        a = 120 * q
        k.box((15 + 3 * math.sin(math.radians(a)), 17, 15 + 3 * math.cos(math.radians(a))), (2, 11, 2), "log bark rich", 2, turn=(-14 * math.cos(math.radians(a)) * -1, 0, 14 * math.sin(math.radians(a)) * -1))
    k.box((13.5, 15, 13.5), (5, 3, 5), CORD, 4, side=bands((1, 1, CORD, 2)))
    k.box((12.5, 23, 12.5), (7, 4, 7), "straw rich", 3, side=grain("straw rich", 3, True))
    k.box((13, 26, 13), (6, 3, 6), "coal", 2)
    glows(k)
    k.box((13.6, 28.6, 13.6), (5, 2, 5), "ember rich", 5)
    state_(k, "placed", None, [("torch flame", (16, 30, 16))])


def clay_lamp(k):
    k.drum((16, 0, 16), (2, 9), "y", CLAY, 3, 4)
    k.drum((16, 1.6, 16), (3, 13), "y", CLAY, 4, 4)
    lid(k, (16, 3.8, 16), 12, round_(lambda x, y, r: ("bakelite rich", 3 if r > 2 else 4), (CLAY, 5), 1.6))
    k.box((14, 2.4, 7), (4, 2, 5), CLAY, 4)
    k.box((14.5, 1.6, 21.4), (3, 5, 2), CLAY, 3)
    k.box((15.5, 4, 8), (1, 2, 2), CORD, 5)
    glows(k)
    k.box((15, 5.6, 7.6), (2, 3, 2), "ember rich", 6)
    k.box((15.5, 8.2, 8.1), (1, 2, 1), "lamp", 4)


def clay_jar(k):
    zig = lambda y: lambda f: [f.set(x, y + (x % 4 if x % 4 < 3 else 1), "bakelite rich", 1) for x in range(f.w)]
    for y, h, w, mark in ((0, 3, 13, None), (2.6, 4, 18, None), (6, 9, 22, zig(3)), (14.6, 4, 19, None), (18, 3, 14, None)):
        k.drum((16, y, 16), (h, w), "y", CLAY, 4 if y else 3, 4, **({"side": mark} if mark else {}))
    k.drum((16, 20.6, 16), (3, 10), "y", CLAY, 3, 4)
    k.drum((16, 23.4, 16), (2, 13), "y", CLAY, 5, 4)
    lid(k, (16, 24.6, 16), 13, round_(lambda x, y, r: ("bakelite rich", 0), (CLAY, 5), 2))
    for x in (5.4, 24.6):
        k.box((x, 14, 14.5), (2, 7, 3), CLAY, 3)
        k.box((x + (1.4 if x < 16 else -3.4), 19.6, 14.52), (4, 2, 3), CLAY, 4)


def hide_rug(k):
    fur = "deer coat rich"
    pale = lambda f: (pelt(fur, 4, 1)(f), [f.set(f.w // 2 + dx, y, "deer pale rich", 4 - abs(dx)) for y in range(3, f.h - 3) for dx in (-2, -1, 0, 1) if f.rnd.random() < 0.85])
    k.box((7, 0, 4), (18, 1, 24), fur, 4, top=pale)
    for x, z, w, d, t in ((2, 3, 8, 6, 28), (22, 3, 8, 6, -28), (2, 22, 8, 7, -30), (22, 22, 8, 7, 30)):
        k.box((x, 0.08, z), (w, 1, d), fur, 3, turn=(0, t, 0), top=pelt(fur, 3, 1))
    k.box((12.5, 0.1, 0.6), (7, 1, 5), fur, 5, top=pelt(fur, 5, 1))
    k.box((15, 0.12, 27), (2, 1, 4), fur, 2)


def drying_rack(k):
    for x in (2, 28):
        for t in (13, -13):
            k.box((x, 0, 15), (2, 30, 2), WOOD, 2, turn=(t, 0, 0), side=grain("log bark rich", 3, True))
        k.box((x - 0.5, 24, 14.4), (3, 3, 3), CORD, 4)
    k.box((0, 26.6, 15), (32, 2, 2), WOOD, 3, side=grain("log bark rich", 4))
    k.part = "hides"
    k.hinge["hides"] = (16, 27, 16)
    k.box((5, 9, 15.6), (12, 18, 1), HIDE, 5, front=pelt(HIDE, 5, 1), back=pelt("deer coat rich", 4, 1), **{s: clear for s in ("left", "right", "foot")})
    for q in range(3):
        k.box((19 + 3 * q, 15 - q % 2 * 2, 15.6), (2, 12 + q % 2 * 2, 1), "meat rich", 2 + q % 2, side=bands((0, 2, CORD, 4)))
    clip(k, "sway", 3, [("hides", 0, {"turn": [0, 0, 0]}), ("hides", 0.75, {"turn": [5, 0, 0]}, "smooth"), ("hides", 1.5, {"turn": [0, 0, 0]}), ("hides", 2.25, {"turn": [-4, 0, 0]}, "smooth"), ("hides", 3, {"turn": [0, 0, 0]})], "wind")


def hide_screen(k):
    pole = grain("log bark rich", 3, True)
    fence(k, lambda k: (k.box((14.5, 0, 14.5), (3, 33, 3), WOOD, 2, side=pole), k.box((14, 28, 14), (4, 2, 4), CORD, 4), k.box((14, 5, 14), (4, 2, 4), CORD, 4)),
          lambda k: (k.box((17, 28.4, 15.4), (15, 1, 1), WOOD, 2), k.box((17, 5.4, 15.4), (15, 1, 1), WOOD, 2),
                     k.box((18, 3, 15.5), (14, 28, 1), HIDE, 5, front=hide_panel, back=hide_panel, left=clear, right=clear)))


def hide_panel(f):
    """Skins stitched together, a red hand's row of dots across."""
    pelt("deer pale rich", 2)(f)
    for y in range(f.h):
        if y % 3:
            f.set(f.w // 2, y, HIDE, 2)
    for x in range(1, f.w, 3):
        f.set(x, 7, "red petal rich", 2)
        f.set(x + 1, 8, "red petal rich", 2)
        f.set(x, 9, "red petal rich", 2)
        f.set(x, 0, CORD, 2)
        f.set(x, f.h - 1, CORD, 2)


def cairn(k):
    y = 0
    for w, d, h, t in ((22, 18, 6, 8), (18, 16, 5, 40), (15, 12, 5, -12), (12, 11, 5, 25), (9, 8, 4, 66), (6, 6, 4, 10)):
        k.box((16 - w / 2, y, 16 - d / 2), (w, h, d), STONE, 4 if h < 6 else 3, turn=(0, t, 0))
        k.box((16 - w / 2 + 1, y + 0.6, 16 - d / 2 - 1), (w - 2, h - 1, d + 2), STONE, 3, turn=(0, t + 7, 0), top=lambda f: [f.set(x, z, "fern rich", 2) for x in range(f.w) for z in range(f.h) if f.rnd.random() < 0.12])
        y += h - 0.4


# --- The steam works: bronze, dark iron, leather, and wheels that turn.

def bronze_railing(k):
    fence(k, lambda k: (k.box((13, 0, 13), (6, 2, 6), IRON, 3), k.drum((16, 2, 16), (26, 4), "y", BRONZE, 3, 2), k.drum((16, 13, 16), (3, 6), "y", BRONZE, 5, 3), ball(k, (16, 30, 16), 3, lambda h: (BRONZE, 5 if h > 0 else 3))),
          lambda k: (k.box((17.5, 25, 14.5), (15, 3, 3), BRONZE, 4), k.box((17.5, 13.6, 15), (15, 2, 2), BRONZE, 3), k.box((17.5, 3.6, 15), (15, 2, 2), BRONZE, 3),
                     *(k.box((x, 5, 15.5), (1, 20, 1), IRON, 4) for x in (21, 25, 29)), k.box((22, 17, 15.2), (7, 5, 1), BRONZE, 5, front=wheel_of(BRONZE, 4), back=wheel_of(BRONZE, 4), **{s: clear for s in ("left", "right", "top", "foot")})))


def wheel_of(ramp, i):
    return lambda f: (clear(f), [f.set(x, y, ramp, i) for x in range(f.w) for y in range(f.h) if x in (0, f.w - 1) or y in (0, f.h - 1) or x == f.w // 2 or y == f.h // 2])


def gas_lamp(k):
    k.box((12, 6, 30), (8, 20, 2), IRON, 3, 0.03, front=lambda f: f.frame(IRON, 4, 1))
    k.drum((16, 12, 28), (2, 5), "z", BRONZE, 4, 3)
    k.box((15, 11, 17), (2, 2, 12), BRONZE, 3)
    k.box((15, 11, 17.2), (2, 4, 2), BRONZE, 4)
    k.drum((16, 14.6, 18.2), (2, 9), "y", BRONZE, 4, 4)
    k.drum((16, 26, 18.2), (2, 8), "y", BRONZE, 5, 4)
    k.drum((16, 28, 18.2), (2, 4), "y", BRONZE, 3, 3)
    for q in range(4):
        a = math.radians(45 + 90 * q)
        k.box((15.5 + 5 * math.cos(a), 16, 17.7 + 5 * math.sin(a)), (1, 11, 1), BRONZE, 3)
    glows(k)
    k.drum((16, 16.4, 18.2), (10, 7), "y", "lamp", 3, 4, side=lambda f: (even("lamp", 3)(f), f.rect(1, 3, f.w - 2, 4, "lamp", 4)))


def turning_gears(k):
    k.box((1, 1, 30), (30, 30, 2), IRON, 2, 0.03, front=lambda f: f.frame(IRON, 4, 2))
    for part, at, r, wide, ramp, i, n in (("big", (11.5, 19.5, 25), 8.6, 3, BRONZE, 4, 12), ("small", (22.6, 9.6, 25), 4.6, 3, COPPER, 1, 7), ("top", (24.6, 24.3, 26), 4, 2, STEEL, 4, 6)):
        k.part = part
        k.hinge[part] = at
        cog(k, at, r, wide, ramp, i, n)
        k.box((at[0] - 0.5, at[1] - r + 1, at[2] - 0.4), (1, round(2 * r) - 2, 1), DARK, 1)
    clip(k, "turn", 12, round_and_round("big", 2, 12, 1) + round_and_round("small", 2, 12, 2, -1) + round_and_round("top", 2, 12, 2, -1))


def puffing_pipes(k):
    k.drum((8, 0, 27), (32, 6), "y", COPPER, 2, 3, side=bands((6, 2, BRONZE, 4), (24, 2, BRONZE, 4)))
    k.drum((20, 0, 28), (17, 4), "y", COPPER, 1, 3, side=bands((9, 1, BRONZE, 4)))
    k.box((18, 16, 26), (4, 4, 4), BRONZE, 4)
    k.box((10.5, 16.5, 26.5), (8, 3, 3), COPPER, 2)
    k.box((21.6, 16.6, 26.6), (6, 3, 3), COPPER, 1)
    k.box((26.6, 16, 26), (4, 5, 4), BRONZE, 3)
    k.box((27.6, 20.6, 27), (2, 5, 2), BRONZE, 5)
    k.box((27, 25, 26.4), (3, 2, 3), DARK, 3)
    lid(k, (20, 8, 25), 10, spokes("red petal rich", 3, DARK, 3, 5), True, False)
    k.box((19.5, 7.5, 24), (1, 1, 3), DARK, 3)
    k.drum((8, 20, 23), (2, 9), "z", BRONZE, 4, 4)
    lid(k, (8, 20, 22.3), 8, round_(lambda x, y, r: ("red petal rich", 4) if abs(x - y) < 1 and x > -1 else ("glint rich", 5), (DARK, 1)), False, False)
    state_(k, "placed", None, [("steam wisp", (28.5, 27, 28))])


def globe(k):
    k.drum((16, 0, 16), (2, 16), "y", "walnut rich", 4, 4)
    k.drum((16, 2, 16), (2, 11), "y", "walnut rich", 5, 4)
    k.drum((16, 3.6, 16), (5, 4), "y", BRONZE, 4, 3)
    for a in range(-90, 91, 30):
        b = math.radians(a)
        k.box((16 + 11.6 * math.cos(b) - 1, 18.6 + 11.6 * math.sin(b) - 3, 15), (2, 6, 2), BRONZE, 4, turn=(0, 0, a))
    k.part = "ball"
    k.hinge["ball"] = (16, 18.6, 16)
    land = lambda f: [f.set(x, y, "malachite rich" if f.rnd.random() < 0.8 else "sand", 3 if f.rnd.random() < 0.8 else 2) for a, b, r in [(f.rnd.random() * f.w, f.rnd.random() * f.h, f.rnd.uniform(1, 2.6)) for _ in range(max(1, f.w // 7))] for x in range(f.w) for y in range(f.h) if (x - a) ** 2 + (y - b) ** 2 < r * r]
    n, r = 9, 9.5
    for q in range(n):
        h = -1 + (2 * q + 1) / n
        wide = max(4, round(2 * r * math.sqrt(1 - h * h)))
        what = (WHITE, 7) if abs(h) > 0.8 else ("mandrill blue rich", 4)
        k.drum((16, 18.6 + h * r - r / n, 16), (3, wide), "y", *what, 4, **({} if abs(h) > 0.8 else {"side": land}))
    clip(k, "turn", 24, round_and_round("ball", 1, 24))


def bronze_stool(k):
    k.drum((16, 0, 16), (2, 18), "y", IRON, 3, 4)
    k.drum((16, 1.6, 16), (10, 4), "y", BRONZE, 3, 3)
    k.drum((16, 5, 16), (2, 7), "y", BRONZE, 5, 4)
    k.drum((16, 10.6, 16), (2, 15), "y", BRONZE, 4, 4)
    k.drum((16, 12.2, 16), (2, 17), "y", "leather rich", 5, 4, side=bands((1, 1, BRONZE, 4)))
    lid(k, (16, 13.4, 16), 17, round_(lambda x, y, r: (HIDE, 2 if r < 1 or r > 1 and (abs(x) < 0.6 or abs(y) < 0.6) else 5 if (int(x * 3) ^ int(y * 5)) % 5 else 6), (HIDE, 4)))


def riveted_table(k):
    k.box((0, 24, 0), (32, 3, 32), IRON, 3, 0.03, side=lambda f: [f.set(x, 1, BRONZE, 5) for x in range(2, f.w, 5)], top=lambda f: (f.frame(BRONZE, 4, 2), f.rect(3, 3, f.w - 6, f.h - 6, HIDE, 4), pelt_in(f)))
    for x in (2, 26):
        for z in (2, 26):
            k.box((x, 0, z), (4, 24, 4), IRON, 3, 0.04)
            k.box((x - 0.6, 0, z - 0.6), (5, 2, 5), BRONZE, 4)
            k.box((x - 0.3, 20, z - 0.3), (5, 3, 5), BRONZE, 3)
    k.box((4, 7, 15), (24, 2, 2), BRONZE, 3)
    for x in (3.2, 26.8):
        k.box((x, 7, 5), (2, 2, 22), BRONZE, 3)
    cog(k, (16, 8, 14), 4.6, 2, COPPER, 2, 8)


def pelt_in(f):
    for y in range(3, f.h - 3):
        for x in range(3, f.w - 3):
            if f.rnd.random() < 0.3:
                f.set(x, y, HIDE, f.rnd.choice((3, 5)))


def iron_window(k):
    k.box((0, 0, 14), (32, 2, 4), IRON, 3)
    k.box((0, 30, 14), (32, 2, 4), IRON, 4)
    for x in (0, 30):
        k.box((x, 2, 14.02), (2, 28, 4), IRON, 3)
    for x in (10, 20.4):
        k.box((x, 2, 15), (1, 28, 2), IRON, 4)
    for y in (11, 21):
        k.box((2, y, 15.02), (28, 1, 2), IRON, 4)
    k.box((14, 14, 14.4), (4, 4, 3), BRONZE, 5)
    def panes(f):
        clear(f)
        for q in range(6):
            for x, y in ((1, 17), (11, 7), (12, 7), (11, 26), (20, 17), (21, 17)):
                f.set(x + q, y - q, "rock crystal", 5)
        for x0, y0, r in ((0, 0, "honey calcite"), (19, 0, "verdigris rich"), (0, 20, "verdigris rich"), (19, 20, "honey calcite")):
            for x in range(9):
                for y in range(9):
                    f.set(x0 + x, y0 + y, r, 4 if x == y or x + y == 8 else 3 if (x < y) == (x + y < 8) else 2)
    k.box((2, 2, 15.5), (28, 28, 1), "rock crystal", 4, front=panes, back=panes, **{s: clear for s in ("left", "right", "top", "foot")})


def beam_engine(k):
    """A small engine on a plinth: its beam rocks, its wheel turns."""
    k.box((2, 0, 7), (28, 4, 18), "walnut rich", 4, side=bands((0, 1, "walnut rich", 6)))
    k.box((4, 4, 9), (24, 1, 14), BRONZE, 4)
    k.drum((8, 5, 16), (9, 7), "y", BRONZE, 4, 4, side=bands((0, 1, BRONZE, 6), (8, 1, BRONZE, 2)))
    k.box((14.5, 5, 13), (3, 15, 1), IRON, 4)
    k.box((14.5, 5, 18), (3, 15, 1), IRON, 4)
    k.box((22, 5, 12), (2, 6, 1), IRON, 3)
    k.box((22, 5, 20), (2, 6, 1), IRON, 3)
    k.box((26, 5, 19), (2, 4, 2), COPPER, 3)
    k.part = "beam"
    k.hinge["beam"] = (16, 19, 16)
    k.box((6, 18, 15), (20, 3, 2), "red petal rich", 2, 0.02)
    k.box((15, 18.4, 12.4), (2, 2, 7), BRONZE, 5)
    k.part = "rod"
    k.hinge["rod"] = (8, 14, 16)
    k.box((7.5, 10, 15.5), (1, 10, 1), STEEL, 6)
    k.part = "wheel"
    k.hinge["wheel"] = (23, 10.5, 16)
    for z in (14.6, 15.4, 16.2):
        lid(k, (23, 10.5, z), 14, spokes("red petal rich", 3, BRONZE, 5), True, False)
    k.box((22.5, 10, 11.6), (1, 1, 9), STEEL, 5)
    keys = round_and_round("wheel", 2, 2)
    for q in range(5):
        s = (0, 1, 0, -1, 0)[q]
        keys += [("beam", 0.5 * q, {"turn": [0, 0, 9 * s]}, "smooth"), ("rod", 0.5 * q, {"move": [0, -0.33 * s, 0]}, "smooth")]
    clip(k, "run", 2, keys, effects=[("steam wisp", (8, 15, 16))])


# --- The electric works: painted steel, plastic, wire, and light in colours.

def neon(ramp, lit, end):
    def draw(k):
        for x in (6, 24):
            k.box((x, 13, 27), (2, 6, 5), DARK, 3)
        k.box((0, 14.6, 29.6), (32, 3, 2), CHIP, 3)
        for x in (0, 30.5):
            k.box((x, 14.4, 25.4), (1, 3, 3), end, 2)
        glows(k)
        k.box((0.5, 14.9, 25.9), (31, 2, 2), ramp, lit, every=even(ramp, lit), front=lambda f: (even(ramp, lit)(f), f.rect(0, 0, f.w, 1, ramp, lit + 1)))
    return draw


def shade_lamp(k):
    k.box((15.5, 18, 15.5), (1, 14, 1), DARK, 2)
    k.box((14, 30.6, 14), (4, 2, 4), DARK, 3)
    k.drum((16, 16, 16), (4, 5), "y", DARK, 3, 4)
    inside = lambda f: even(WHITE, 6)(f)
    for y, h, w in ((14, 2, 10), (12, 2, 16), (9.6, 3, 21)):
        k.drum((16, y, 16), (h, w), "y", "glaze green rich", 3, 4, foot=inside)
    k.drum((16, 9, 16), (1, 22), "y", "glaze green rich", 5, 4, foot=inside)
    glows(k)
    k.drum((16, 7, 16), (3, 7), "y", "lamp", 4, 3, side=even("lamp", 4), foot=even("lamp", 4))


def warning_light(k):
    k.drum((16, 0, 16), (3, 14), "y", DARK, 3, 4)
    k.drum((16, 2.6, 16), (2, 11), "y", TIN, 4, 4)
    k.drum((16, 14, 16), (2, 6), "y", "ember rich", 4, 4)
    glows(k)
    k.drum((16, 4.4, 16), (10, 9), "y", "native copper rich", 5, 4, side=lambda f: (even("native copper rich", 4)(f), f.rect(0, 3, f.w, 3, "native copper rich", 6)))
    k.part = "shade"
    k.hinge["shade"] = (16, 8, 16)
    for t in (-45, 0, 45):
        a = math.radians(t)
        k.box((16 + 4.7 * math.sin(a) - 2, 4.6, 16 + 4.7 * math.cos(a) - 0.5), (4, 9, 1), "ember rich", 1, turn=(0, t, 0), every=even("ember rich", 1))
    clip(k, "turn", 1.4, round_and_round("shade", 1, 1.4))


def tesla_coil(k):
    k.box((4, 0, 4), (24, 3, 24), DARK, 3, side=lambda f: f.stripes(0, 0, f.w, f.h))
    k.drum((16, 3, 16), (3, 20), "y", COPPER, 2, 4, side=bands((1, 1, COPPER, 0)))
    k.drum((16, 5.4, 16), (17, 7), "y", COPPER, 2, 4, side=lambda f: [f.rect(0, y, f.w, 1, COPPER, 0 if y % 4 else 4) for y in range(0, f.h, 2)])
    k.drum((16, 22, 16), (2, 10), "y", WHITE, 6, 4)
    k.drum((16, 24, 16), (5, 20), "y", TIN, 5, 4, side=bands((0, 1, TIN, 7), (4, 1, TIN, 2)))
    k.drum((16, 25, 16), (3, 23), "y", TIN, 6, 4)
    k.drum((16, 28.8, 16), (2, 7), "y", TIN, 4, 3)
    state_(k, "placed", None, [("coil spark", (26, 27, 16)), ("coil spark", (8, 27, 23)), ("coil spark", (12, 27, 6))])


def desk_fan(k):
    k.drum((16, 0, 16), (2, 14), "y", "mandrill blue rich", 3, 4)
    k.box((14.5, 2, 15), (3, 9, 3), TIN, 4)
    k.drum((16, 15, 15), (8, 7), "z", "mandrill blue rich", 4, 4)
    def grille(f):
        clear(f)
        c = f.w / 2
        for y in range(f.h):
            for x in range(f.w):
                u, v = x + 0.5 - c, y + 0.5 - c
                r = math.hypot(u, v)
                if r < c and (r > c - 1.3 or int(r) == 5 or r < 2 or abs(u) < 1 or abs(v) < 1 or abs(abs(u) - abs(v)) < 0.6):
                    f.set(x, y, TIN, 6 if r > c - 1.3 else 4)
    for z in (8, 14):
        k.box((6, 5, z), (20, 20, 1), TIN, 5, front=grille, back=grille, **{s: clear for s in ("left", "right", "top", "foot")})
    k.part = "blades"
    k.hinge["blades"] = (16, 15, 11.5)
    for q in range(4):
        a = math.radians(90 * q)
        k.box((16 + 4.6 * math.cos(a) - 4, 15 + 4.6 * math.sin(a) - 2.5, 11), (8, 5, 1), WHITE, 6, turn=(20, 0, 90 * q))
    k.drum((16, 15, 9.6), (4, 5), "z", TIN, 4, 3)
    clip(k, "spin", 0.5, round_and_round("blades", 2, 0.5))


def radio(k):
    k.box((4, 0, 11), (24, 15, 11), "bakelite rich", 4, front=lambda f: (f.rect(10, 1, 13, f.h - 2, "bakelite rich", 2), [f.rect(11, y, 11, 1, BRONZE, 4) for y in range(2, f.h - 2, 2)]))
    k.box((5, 14.6, 12), (22, 2, 9), "bakelite rich", 5)
    k.box((9, 17.6, 15.5), (14, 1, 2), TIN, 5)
    for x in (9, 22):
        k.box((x, 16, 15.52), (1, 2, 2), TIN, 4)
    for x in (19.4, 24):
        k.drum((x + 1, 4, 10), (2, 4), "z", TIN, 5, 3)
    k.box((25.4, 15, 19), (1, 15, 1), TIN, 6, turn=(0, 0, -16))
    glows(k)
    k.box((18.4, 8, 10.6), (9, 4, 1), "honey calcite", 4, front=lambda f: (even("honey calcite", 4)(f), [f.set(x, 3, "bakelite rich", 1) for x in range(0, f.w, 2)], f.rect(5, 0, 1, 4, "red petal rich", 4)))


def swivel_chair(k, seat=("red petal rich", 2), metal=TIN):
    for q in range(5):
        a = math.radians(72 * q)
        k.box((16 + 5.4 * math.sin(a) - 1, 2, 16 + 5.4 * math.cos(a) - 5), (2, 2, 10), metal, 3, turn=(0, 72 * q, 0))
        k.box((16 + 10 * math.sin(a) - 1, 0, 16 + 10 * math.cos(a) - 1), (2, 2, 2), DARK, 2)
    k.drum((16, 3.6, 16), (9, 4), "y", metal, 4, 3)
    k.box((5, 12, 5), (22, 3, 21), *seat, side=bands((2, 1, DARK, 2)))
    k.box((6, 14.4, 6), (20, 1, 19), seat[0], seat[1] + 1)
    k.box((14, 12, 26), (4, 9, 2), metal, 3)
    k.box((6, 18, 24.4), (20, 15, 3), *seat, turn=(6, 0, 0), front=lambda f: f.rect(2, 7, f.w - 4, 1, seat[0], seat[1] - 1))
    for x in (3, 26):
        k.box((x, 20, 9), (3, 2, 13), DARK, 3)
        k.box((x + 0.5, 13.4, 18), (2, 7, 2), metal, 4)


def steel_desk(k):
    green = "verdigris rich"
    k.box((0, 24, 0), (32, 2, 32), TIN, 4, top=lambda f: (f.rect(1, 1, f.w - 2, f.h - 2, green, 1), [f.set(x, y, green, 2) for x in range(1, f.w - 1) for y in range(1, f.h - 1) if f.rnd.random() < 0.12]))
    k.box((1, 1, 2), (11, 23, 28), green, 3, front=lambda f: [(f.rect(0, y, f.w, 1, green, 0), f.rect(4, y + 3, 3, 1, TIN, 6)) for y in (0, 8, 16)])
    k.box((28, 0, 2), (3, 24, 28), green, 3)
    k.box((12, 10, 28), (16, 14, 1), green, 2)
    k.box((15, 26, 6), (9, 1, 12), "white petal rich", 6, turn=(0, 8, 0), top=lambda f: [f.rect(1, y, f.w - 3, 1, CHIP, 4) for y in range(2, f.h - 1, 2)])
    k.box((25, 26, 8), (1, 1, 6), "yellow petal rich", 4, turn=(0, -20, 0))
    k.drum((6, 26, 22), (4, 4), "y", WHITE, 6, 3, top=lambda f: f.rect(1, 1, f.w - 2, f.h - 2, "bakelite rich", 1))


def chain_fence(k):
    fence(k, lambda k: (k.box((12, 0, 12), (8, 1, 8), STONE, 5), k.drum((16, 1, 16), (32, 3), "y", TIN, 4, 2), k.box((14, 32, 14), (4, 1, 4), TIN, 5)),
          lambda k: (k.box((17, 30, 15.5), (15, 1, 1), TIN, 5), k.box((17, 2, 15.5), (15, 1, 1), TIN, 4),
                     k.box((16.5, 3, 15.6), (16, 27, 1), TIN, 4, front=mesh(TIN, 4), back=mesh(TIN, 4), **{s: clear for s in ("left", "right", "top", "foot")})))


def cone(k):
    o = ("native copper rich", 4)
    k.box((6, 0, 6), (20, 2, 20), DARK, 3)
    for y, h, w, c in ((2, 3, 14, o), (5, 3, 12, o), (8, 3, 11, (WHITE, 7)), (11, 3, 10, (WHITE, 7)), (14, 3, 8, o), (17, 3, 7, (WHITE, 7)), (20, 3, 5, o), (23, 3, 4, o)):
        k.drum((16, y, 16), (h, w), "y", *c, 4)


def reel_table(k):
    end = lambda f: round_(lambda x, y, r: (WOOD, 3 + int(r) % 2 if int(x + 40) % 5 else 1), (WOOD, 2))(f)
    for y in (0, 17):
        k.drum((16, y, 16), (3, 29), "y", WOOD, 3, 4, side=grain(WOOD, 3))
    for q in range(4):
        a = math.radians(45 + 90 * q)
        k.box((15 + 10 * math.cos(a), 20, 15 + 10 * math.sin(a)), (2, 1, 2), IRON, 4)
    k.drum((16, 3, 16), (14, 17), "y", CHIP, 3, 4, side=lambda f: [f.rect(0, y, f.w, 1, CHIP if (y // 2) % 4 else "native copper rich", 2 if y % 2 else 4) for y in range(f.h)])
    k.drum((16, 19.8, 16), (1, 5), "y", IRON, 2, 3)
    k.drum((9, 20, 11), (4, 4), "y", "red petal rich", 3, 3)


# --- The computer room: dark cases, white glass, cold light.

def leds(f, rows, step=2):
    """Rows of small lamps, most green, some amber or blue, some out; the rest of the face open."""
    clear(f)
    for y in rows:
        for x in range(2, f.w - 2, step):
            what = f.rnd.choice((("foxfire", 4), ("foxfire", 4), ("foxfire", 3), ("honey calcite", 4), ("cold light", 4), None))
            if what:
                f.set(x, y, *what)


def server_rack(k):
    slots = lambda f: [(f.rect(1, y, f.w - 2, 5, CHIP, 3), f.rect(1, y + 5, f.w - 2, 1, CHIP, 0), f.rect(3, y + 1, 11, 3, CHIP, 1), [f.set(x, y + 2, CHIP, 5) for x in range(4, 14, 2)]) for y in range(2, 26, 6)]
    k.box((1, 0, 3), (30, 32, 27), CHIP, 3, front=slots, side=lambda f: f.louvres(4, 6, f.w - 8, 18, CHIP, 3, 3))
    for x in (0.4, 29.6):
        k.box((x, 0.2, 1.6), (2, 32, 3), CHIP, 5)
    k.box((3, 29.4, 1.8), (26, 2, 2), CHIP, 5)
    glows(k)
    k.box((3, 2, 2.3), (12, 26, 1), CHIP, 2, front=lambda f: leds(f, [y for r in range(1, 25, 6) for y in (r, r + 2)]), **only("front"))
    k.box((12, 30, 1.4), (8, 1, 1), "cold light", 4, every=even("cold light", 4))
    # black slips before the lamps step up and down: they blink
    k.part = "blink"
    k.hinge["blink"] = (16, 16, 2)
    k.box((3, 2, 1.9), (12, 26, 1), CHIP, 2, front=lambda f: (clear(f), [f.set(x, y, CHIP, 1) for y in range(f.h) for x in range(f.w) if (x * 7 + y * 5) % 11 < 4]), **only("front"))
    n = 8
    clip(k, "blink", 2.4, [("blink", 2.4 * q / n, {"move": [0, 0.25 * ((0, 2, 1, 3, 0, 1, 3, 2, 0)[q]), 0]}, "step") for q in range(n + 1)])


def hologram(k):
    k.drum((16, 0, 16), (3, 24), "y", CHIP, 3, 4)
    k.drum((16, 3, 16), (6, 18), "y", CHIP, 4, 4, side=bands((2, 1, "cold light", 3)))
    k.drum((16, 9, 16), (2, 23), "y", CHIP, 3, 4, side=bands((0, 1, "cold light", 4)))
    glows(k)
    k.hinge["glow"] = (16, 21, 16)
    k.drum((16, 10.6, 16), (1, 15), "y", "cold light", 3, 4)
    lid(k, (16, 10.9, 16), 15, round_(lambda x, y, r: ("cold light", 3 if int(r) % 3 else 5)))
    def ring(f):
        clear(f)
        c = f.w / 2
        for y in range(f.h):
            for x in range(f.w):
                if c - 1.1 < math.hypot(x + 0.5 - c, y + 0.5 - c) < c:
                    f.set(x, y, "cold light", 4 + ((x + y) % 5 == 0))
    # a globe of wire: four rings on end through the poles, three lying, and its land in patches
    for q in range(4):
        k.box((7, 13, 15.5), (18, 18, 1), "cold light", 4, turn=(0, 45 * q, 0) if q else None, front=ring, back=ring, **{s: clear for s in ("left", "right", "top", "foot")})
    for y, w in ((17, 16), (21.5, 18), (26, 16)):
        k.box((16 - w / 2, y, 16 - w / 2), (w, 1, w), "cold light", 4, top=ring, foot=ring, **{s: clear for s in ("left", "right", "front", "back")})
    for q in range(9):
        t, h = 137.5 * q, (0.1, 0.45, -0.35, 0.6, -0.1, 0.3, -0.55, 0.15, -0.25)[q]
        c = 8.2 * math.sqrt(1 - h * h)
        k.box((16 + c * math.sin(math.radians(t)) - 2.5, 20.4 + 8.2 * h, 16 + c * math.cos(math.radians(t)) - 0.5), (5 - q % 3, 3 + q % 2, 1), "foxfire", 4, turn=(0, t, 0), every=even("foxfire", 4 - q % 2))
    clip(k, "turn", 10, round_and_round("glow", 1, 10))


def wall_screen(k):
    k.box((0, 5, 29), (32, 22, 3), CHIP, 4)
    k.box((1, 6, 28.6), (30, 20, 1), CHIP, 1)
    k.box((13, 3.4, 29.2), (6, 2, 2), CHIP, 5)
    glows(k)

    def graph(f):
        f.rect(0, 0, f.w, f.h, "cold light", 0)
        for x in range(0, f.w, 7):
            f.rect(x, 0, 1, f.h, "cold light", 1)
        for y in range(0, f.h, 6):
            f.rect(0, y, f.w, 1, "cold light", 1)
        y = 13
        for x in range(1, f.w - 9):
            y = max(3, min(f.h - 3, y + f.rnd.choice((-2, -1, -1, 0, 1, 1))))
            f.set(x, y, "foxfire", 4)
            for b in range(y + 1, f.h):
                if (b + x) % 2:
                    f.set(x, b, "foxfire", 1)
        for q, (r, i) in enumerate((("honey calcite", 4), ("cold light", 4), ("foxfire", 4), ("spinel", 4))):
            f.rect(f.w - 7, 2 + q * 4, f.rnd.randrange(3, 7), 2, r, i)
        f.rect(1, 1, 8, 1, "cold light", 5)
    k.box((2, 7, 28.2), (28, 18, 1), "cold light", 1, front=graph, **only("front"))


def console_desk(k):
    k.box((0, 22, 3), (32, 2, 29), WHITE, 6, side=bands((0, 1, WHITE, 7), (1, 1, "cold light", 3)))
    for x in (1, 28):
        k.box((x, 0, 6), (3, 22, 24), CHIP, 3)
    k.box((4, 12, 27), (24, 9, 1), CHIP, 2)
    k.box((8, 24, 8), (16, 1, 6), CHIP, 4, top=lambda f: [f.set(x, y, CHIP, 1 if (x + y) % 2 else 6) for x in range(1, f.w - 1) for y in range(1, f.h - 1)])
    k.box((26, 24, 10), (2, 1, 3), WHITE, 7)
    for x, t in ((1.6, 14), (16.4, -14)):
        k.box((x, 27.6, 21), (14, 10, 2), CHIP, 3, turn=(0, t, 0))
    k.box((14.5, 24, 24), (3, 8, 2), CHIP, 4)
    k.box((11, 24, 22), (10, 1, 6), CHIP, 3)
    glows(k)
    code = lambda f: (f.rect(0, 0, f.w, f.h, "cold light", 0), [f.rect(1 + f.rnd.randrange(3), y, f.rnd.randrange(3, 9), 1, *f.rnd.choice((("cold light", 4), ("foxfire", 4), ("honey calcite", 3)))) for y in range(1, f.h, 2)])
    for x, t in ((2.7, 14), (17.3, -14)):
        k.box((x, 28.5, 20.6), (12, 8, 1), "cold light", 1, turn=(0, t, 0), front=code, **only("front"))


def light_strip(ramp, i):
    def draw(k):
        k.box((0, 14, 30.6), (32, 4, 2), WHITE, 6, side=bands((0, 1, WHITE, 7), (3, 1, WHITE, 4)))
        glows(k)
        k.box((0, 15, 30), (32, 2, 1), ramp, i, every=even(ramp, i), front=lambda f: (even(ramp, i)(f), f.rect(0, 0, f.w, 1, ramp, i + 1)))
    return draw


def cable_tray(k):
    for x in (4, 26):
        for z in (6, 25):
            k.box((x, 22, z), (1, 10, 1), TIN, 5)
        k.box((x - 0.4, 21.4, 6), (2, 1, 20), TIN, 4)
    for z in (6, 25):
        k.box((0, 22, z + 0.02), (32, 3, 1), TIN, 5, side=lambda f: [f.rect(x, 1, 3, 1, TIN, 2) for x in range(2, f.w - 2, 6)])
    for x in range(1, 32, 5):
        k.box((x, 22, 7), (1, 1, 18), TIN, 3)
    for z, w, r, i in ((8, 3, CHIP, 3), (11.6, 2, "cold light", 2), (14, 2, "honey calcite", 2), (16.6, 3, CHIP, 4), (20, 2, "red petal rich", 2), (22.4, 2, "foxfire", 2)):
        k.box((0, 23, z), (32, w, w), r, i, side=lambda f, r=r, i=i: grain(r, i)(f))


def office_plant(k):
    k.box((9, 0, 9), (14, 11, 14), WHITE, 6, side=bands((0, 1, WHITE, 7)), top=lambda f: f.rect(1, 1, f.w - 2, f.h - 2, "dirt", 1))
    k.box((8.6, 0.3, 8.6), (15, 2, 15), CHIP, 4)
    leaf = lambda f: [(f.px[y].__setitem__(x, None) if abs(x + 0.5 - f.w / 2) > (0.6 + 1.9 * math.sin(math.pi * min(1, (f.h - y) / f.h + 0.05))) else f.set(x, y, "broadleaf leaves rich", 5 if abs(x + 0.5 - f.w / 2) < 1 else 3 + (y % 3 == 0))) for y in range(f.h) for x in range(f.w)]
    for q in range(11):
        a, tilt, long = 137.5 * q, 14 + (q * 17) % 30, 19 - (q * 5) % 8
        b, t = math.radians(a), math.radians(tilt)
        # (a blade from the pot's middle, leaning `tilt` towards `a`)
        c = (16 + math.sin(b) * math.sin(t) * long / 2, 11 + math.cos(t) * long / 2, 16 + math.cos(b) * math.sin(t) * long / 2)
        k.box((c[0] - 2.5, c[1] - long / 2, c[2] - 0.5), (5, long, 1), "broadleaf leaves rich", 4, turn=(tilt, a, 0), front=leaf, back=leaf, **{s: clear for s in ("left", "right", "top", "foot")})


def glass_railing(k):
    glass = lambda f: (clear(f), [f.set(x + q, y - q, "rock crystal", 5) for x, y in ((1, 9), (3, 22), (8, 16)) for q in range(5)], f.rect(0, 0, f.w, 1, "rock crystal", 4), f.rect(0, f.h - 1, f.w, 1, "rock crystal", 3))
    fence(k, lambda k: (k.box((13.5, 0, 13.5), (5, 2, 5), CHIP, 4), k.box((14.5, 2, 14.5), (3, 26, 3), TIN, 5), k.box((14, 28, 14), (4, 3, 4), TIN, 6)),
          lambda k: (k.box((17.5, 28.4, 14.5), (15, 2, 3), TIN, 6), k.box((17.5, 2, 15), (15, 1, 2), TIN, 4),
                     k.box((17.5, 3, 15.6), (15, 25, 1), "rock crystal", 4, front=glass, back=glass, **{s: clear for s in ("left", "right", "top", "foot")})))


# --- The space base: white shells, gold foil, plants under lamps, worlds that turn.

def orrery(k):
    k.drum((16, 0, 16), (2, 18), "y", CHIP, 3, 4, side=bands((0, 1, FOIL, 5)))
    k.drum((16, 2, 16), (13, 3), "y", FOIL, 4, 3)
    arms = (("near", 7, 1.6, ("bauxite rich", 4), 0), ("middle", 10.5, 2.4, ("mandrill blue rich", 5), 130), ("far", 14.4, 3, ("sandstone", 3), 250))
    for j, (name, r, size, what, t) in enumerate(arms):
        k.part = name
        k.hinge[name] = (16, 15, 16)
        b, y = math.radians(t), 13.2 + j * 1.4
        for step in range(2):
            m = r * (0.28 + 0.44 * step)
            k.box((16 + math.sin(b) * m - 0.5, y, 16 + math.cos(b) * m - r * 0.24), (1, 1, max(2, round(r * 0.48))), FOIL, 5, turn=(0, t, 0))
        px, pz = 16 + math.sin(b) * r, 16 + math.cos(b) * r
        k.box((px - 0.5, y, pz - 0.5), (1, round(20.6 - y), 1), FOIL, 4)
        ball(k, (px, 21.6, pz), size, lambda h, w=what: w)
        if name == "far":
            k.drum((px, 21.2, pz), (1, 10), "y", "sandstone", 4, 4, top=round_(lambda x, y, r: ("sandstone", 4 if int(r) % 2 else 2)), foot=round_(lambda x, y, r: ("sandstone", 1)))
        if name == "middle":
            k.box((px + 3, 23.4, pz), (1, 1, 1), WHITE, 7)
    glows(k)
    ball(k, (16, 21.6, 16), 3.6, lambda h: ("honey calcite", 4 if abs(h) > 0.5 else 5))
    clip(k, "turn", 24, round_and_round("near", 1, 24, 4) + round_and_round("middle", 1, 24, 2) + round_and_round("far", 1, 24, 1))


def porthole(k):
    k.box((0, 0, 13), (32, 32, 6), WHITE, 5, **dict.fromkeys(("front", "back"), hole_in(13, lambda f: f.frame(WHITE, 6, 2, False))))
    for q in range(16):
        a = math.radians(22.5 * q)
        x, y = 16 + 12.6 * math.cos(a), 16 + 12.6 * math.sin(a)
        k.box((x - 1.5, y - 2.9, 12), (3, 6, 8), TIN, 5 if q % 2 else 4, turn=(0, 0, 22.5 * q))
        if q % 2:
            k.box((x + 1.6 * math.cos(a) - 0.5, y + 1.6 * math.sin(a) - 0.5, 11.4), (1, 1, 9), CHIP, 3)
    shine = lambda f: (clear(f), [f.set(x + q, y - q, "rock crystal", 5) for x, y in ((3, 12), (4, 12), (12, 18)) for q in range(7)])
    k.box((5, 5, 15.5), (22, 22, 1), "rock crystal", 4, front=shine, back=shine, **{s: clear for s in ("left", "right", "top", "foot")})


def hole_in(r, over=None):
    def paint(f):
        if over:
            over(f)
        for y in range(f.h):
            for x in range(f.w):
                if math.hypot(x + 0.5 - f.w / 2, y + 0.5 - f.h / 2) < r:
                    f.px[y][x] = None
    return paint


def flight_chair(k):
    k.box((8, 0, 7), (16, 2, 20), CHIP, 3)
    k.box((12, 2, 11), (8, 9, 10), TIN, 4, side=lambda f: f.louvres(1, 2, f.w - 2, 5, TIN, 3))
    white, pad = (WHITE, 6), ("mandrill blue rich", 3)
    k.box((4, 10, 4), (24, 3, 22), *white)
    k.box((6, 12.4, 4.6), (20, 2, 20), *pad, top=lambda f: [f.rect(x, 0, 1, f.h, pad[0], 2) for x in (6, 13)])
    k.box((4.5, 12, 24), (23, 18, 3), *white, turn=(10, 0, 0))
    k.box((7, 13, 22.4), (18, 14, 2), *pad, turn=(10, 0, 0), front=lambda f: [f.rect(0, y, f.w, 1, pad[0], 2) for y in (4, 9)])
    k.box((9, 28.4, 24.6), (14, 6, 3), *white, turn=(10, 0, 0))
    k.box((10.5, 29, 23.6), (11, 5, 2), *pad, turn=(10, 0, 0))
    for x in (2, 26):
        k.box((x, 17.6, 8), (4, 2, 15), *white)
        k.box((x + 1, 12, 18), (2, 6, 4), TIN, 4)
    k.box((27, 19.4, 9), (2, 4, 2), CHIP, 4)
    k.box((27, 23, 9), (2, 2, 2), "red petal rich", 3)
    for x in (10.4, 19.6):
        k.box((x, 14.6, 21.4), (2, 14, 1), "yellow petal rich", 3, turn=(10, 0, 0))


def plant_tube(k):
    k.drum((16, 0, 16), (5, 24), "y", WHITE, 6, 4, side=bands((3, 1, "spinel", 4)))
    k.drum((16, 5, 16), (2, 20), "y", "dirt", 1, 4)
    k.drum((16, 28, 16), (4, 24), "y", WHITE, 6, 4, side=bands((0, 1, "spinel", 4)))
    for q in range(4):
        a = math.radians(45 + 90 * q)
        k.box((16 + 10.6 * math.cos(a) - 0.5, 5, 16 + 10.6 * math.sin(a) - 0.5), (1, 23, 1), TIN, 5)
    for q in range(12):
        a, y = 137.5 * q, 6.4 + 1.5 * q
        b = math.radians(a)
        k.box((16 + 3.6 * math.sin(b) - 2, y, 16 + 3.6 * math.cos(b) - 3), (4, 1, 6), "broadleaf leaves rich", 4 + q % 3, turn=(-24, a, 0))
        if q % 3 == 1:
            k.box((16 + 6 * math.sin(b) - 1, y - 1.6, 16 + 6 * math.cos(b) - 1), (2, 2, 2), "red petal rich", 4)
    k.box((15.5, 6, 15.5), (1, 20, 1), "broadleaf leaves rich", 3)
    glows(k)
    k.drum((16, 27.3, 16), (1, 17), "y", "spinel", 5, 4, foot=even("spinel", 5), side=even("spinel", 4))
    for q in (1, 3):
        a = math.radians(90 * q)
        k.box((16 + 9.8 * math.cos(a) - 0.5, 7, 16 + 9.8 * math.sin(a) - 0.5), (1, 20, 1), "spinel", 4, every=even("spinel", 4))


def landing_light(k):
    k.drum((16, 0, 16), (2, 14), "y", CHIP, 4, 4)
    k.drum((16, 2, 16), (15, 6), "y", WHITE, 6, 4, side=lambda f: [f.rect(0, y, f.w, 3, "yellow petal rich", 4) for y in (3, 9)])
    k.drum((16, 24, 16), (2, 10), "y", WHITE, 6, 4)
    for q in range(3):
        a = math.radians(120 * q)
        k.box((16 + 4 * math.sin(a) - 0.5, 17, 16 + 4 * math.cos(a) - 0.5), (1, 7, 1), TIN, 5)
    glows(k)
    k.drum((16, 17, 16), (7, 6), "y", "cold light", 4, 4, side=lambda f: (even("cold light", 4)(f), f.rect(0, 2, f.w, 3, "cold light", 5)))


def moon_flag(k):
    """Its cloth hangs from a rod along its top: it flies where no wind blows."""
    for q in range(3):
        k.box((3 + 1.5 * math.cos(q * 2.1), 0, 15 + 1.5 * math.sin(q * 2.1)), (3, 2, 3), "regolith", 1, turn=(0, 30 * q, 0))
    k.box((4, 0.2, 15.5), (1, 42, 1), TIN, 6)
    k.box((4.5, 40, 15.52), (26, 1, 1), TIN, 5)
    k.box((3.5, 42, 15), (2, 2, 2), FOIL, 5)

    def cloth(f):
        f.rect(0, 0, f.w, f.h, "native copper rich", 4)
        c, d = f.w // 2, f.h // 2
        for y in range(f.h):
            for x in range(f.w):
                r = math.hypot(x + 0.5 - c, (y + 0.5 - d))
                a = math.degrees(math.atan2(y + 0.5 - d, x + 0.5 - c)) % 45
                if r < 5 or r < 6.6 and a < 22:
                    f.set(x, y, WHITE, 7)
                if r < 2.4:
                    f.set(x, y, "native copper rich", 4)
                if (x * 2 + y) % 13 < 2 and f.px[y][x] != box.RAMPS[WHITE][7]:
                    f.set(x, y, "native copper rich", 3)
        f.rect(0, 0, f.w, 1, CHIP, 3)
        f.rect(0, f.h - 1, f.w, 1, CHIP, 3)
    k.box((5, 23, 15.6), (25, 17, 1), "native copper rich", 4, front=cloth, back=cloth, left=clear)


def dish_antenna(k):
    k.box((9, 0, 9), (14, 3, 14), CHIP, 3)
    k.drum((16, 3, 16), (9, 6), "y", WHITE, 5, 4, side=bands((2, 1, "red petal rich", 3)))
    k.part = "dish"
    k.hinge["dish"] = (16, 12, 16)
    k.box((12.5, 11.4, 13), (7, 5, 7), WHITE, 6)
    a, inner = math.radians(40), 0
    for d, w in ((0, 10), (1, 16), (2, 20), (3, 24), (4, 27), (5, 29)):
        # (laid back 40 degrees: each ring wider and farther out along the way it looks)
        def ring(f, inner=inner):
            clear(f)
            for y in range(f.h):
                for x in range(f.w):
                    r = math.hypot(x + 0.5 - f.w / 2, y + 0.5 - f.h / 2)
                    if inner / 2 - 0.8 < r < f.w / 2:
                        f.set(x, y, WHITE, 7 if f.w > 28 else 5 + (y > f.h / 2))
        k.box((16 - w / 2, 18 + d * math.sin(a) - w / 2, 15 - d * math.cos(a) - 0.5), (w, w, 1), WHITE, 5, turn=(40, 0, 0), front=ring, back=ring, **{s: clear for s in ("left", "right", "top", "foot")})
        inner = w
    k.box((15.5, 18 + 7 * math.sin(a) - 0.5, 15 - 7 * math.cos(a) - 6), (1, 1, 12), TIN, 5, turn=(40, 0, 0))
    k.box((14.5, 18 + 13 * math.sin(a) - 1.5, 15 - 13 * math.cos(a) - 1.5), (3, 3, 3), "red petal rich", 3, turn=(40, 0, 0))
    clip(k, "look", 16, [("dish", 0, {"turn": [0, -50, 0]}, "smooth"), ("dish", 7, {"turn": [0, 50, 0]}), ("dish", 8, {"turn": [0, 50, 0]}, "smooth"), ("dish", 15, {"turn": [0, -50, 0]}), ("dish", 16, {"turn": [0, -50, 0]})])


def cabin_table(k):
    k.drum((16, 0, 16), (2, 16), "y", CHIP, 4, 4)
    k.drum((16, 2, 16), (21, 5), "y", TIN, 5, 4)
    k.drum((16, 22, 16), (2, 12), "y", TIN, 4, 4)
    k.box((0, 23.6, 0), (32, 2, 32), WHITE, 6, side=bands((0, 1, "mandrill blue rich", 4)), top=lambda f: (f.rect(0, 0, f.w, f.h, "mandrill blue rich", 4), f.rect(1, 1, f.w - 2, f.h - 2, WHITE, 6), f.rect(3, 3, f.w - 6, f.h - 6, WHITE, 7)))
    # a drinking pouch, a tray with its things strapped down
    k.box((6, 25.6, 8), (12, 1, 9), TIN, 5, top=lambda f: (f.rect(1, 1, 4, 7, "ember rich", 4), f.rect(6, 1, 5, 3, "broadleaf leaves rich", 5), f.rect(6, 5, 5, 3, "honey calcite", 4)))
    k.box((22, 25.6, 18), (4, 6, 2), WHITE, 7, front=lambda f: f.rect(0, 2, f.w, 2, "mandrill blue rich", 4))
    k.box((23.5, 31.4, 18.5), (1, 3, 1), "red petal rich", 4)


# --- Walls and floors: 32 px, the same on every side.

def thatch(f):
    for y in range(32):
        for x in range(32):
            lay = (y + (x * 7 % 5)) % 11
            f.set(x, y, "reed winter rich", (1 if lay == 0 else 2 if lay == 1 else 5 if lay == 10 else 3 + (f.rnd.random() < 0.4)) + (x * 13 % 7 == 0) - (x * 5 % 9 == 0))
    for _ in range(26):
        x, y = f.rnd.randrange(32), f.rnd.randrange(32)
        for q in range(f.rnd.randrange(4, 9)):
            f.set((x + (q > 4)) % 32, (y + q) % 32, "reed winter rich", 6)


def daub(f):
    box.ground("fired clay rich", (3, 8), [("straw rich", 4, 16, 3)], 3, ("fired clay rich", 1))(f)
    f.px = [[box.RAMPS["fired clay rich"][min(7, box.RAMPS["fired clay rich"].index(p) + 2)] if p in box.RAMPS["fired clay rich"] else p for p in row] for row in f.px]


def cobbles(f):
    """Loose stones laid in mortar, the pattern whole across the edges."""
    rnd, n = f.rnd, 32
    seeds = [((i + rnd.uniform(0.15, 0.85)) * 32 / 5, (j + rnd.uniform(0.15, 0.85)) * 32 / 6, rnd.choice((3, 4, 4, 5)), rnd.choice((STONE, STONE, STONE, "fired clay rich"))) for i in range(5) for j in range(6)]
    far = lambda a, b: min(abs(a - b), n - abs(a - b))
    for y in range(n):
        for x in range(n):
            d = sorted((math.hypot(far(x, a), 1.15 * far(y, b)), k, r, a, b) for a, b, k, r in seeds)
            if d[1][0] - d[0][0] < 1.1:
                f.set(x, y, STONE, 0)
                continue
            _, k, r, a, b = d[0]
            up = ((y - b + 16) % 32 - 16) + 0.5 * ((x - a + 16) % 32 - 16)
            f.set(x, y, r, k + (up < -1.6) - (up > 1.8) + (rnd.random() < 0.1) - (rnd.random() < 0.12))


def bricks(ramp, i, mortar, j, w=16, h=8, wear=0.12, spread=(-1, 0, 0, 1)):
    def draw(f):
        shade = {}
        for y in range(32):
            row = y // h
            for x in range(32):
                a = (x + (w // 2 if row % 2 else 0)) % 32
                s = shade.setdefault((row, a // w), f.rnd.choice(spread))
                if y % h == h - 1 or a % w == w - 1:
                    f.set(x, y, mortar, j - (f.rnd.random() < 0.3))
                else:
                    f.set(x, y, ramp, i + s + (y % h == 0) - (y % h == h - 2) + (f.rnd.random() < wear) - (f.rnd.random() < wear))
    return draw


def checker(a, i, b, j):
    def draw(f):
        for y in range(32):
            for x in range(32):
                on = (x // 16 + y // 16) % 2
                u, v = x % 16, y % 16
                edge = (u == 0 or v == 0) - (u == 15 or v == 15) * 2
                vein = math.sin((x + 2.2 * y) * math.tau / 32 + 2 * math.sin(y * math.tau / 16)) > 0.93
                f.set(x, y, a if on else b, (i if on else j) + max(-2, edge) + (vein if on else 0) * -1 + (f.rnd.random() < 0.06))
    return draw


def bronze_wall(f):
    f.metal(BRONZE, 3)
    f.frame(BRONZE, 4, 3)
    for a in range(6, 26):
        f.set(a, 6, BRONZE, 1)
        f.set(a, 25, BRONZE, 6)
        f.set(6, a, BRONZE, 1)
        f.set(25, a, BRONZE, 6)
    for y in range(32):
        for x in range(32):
            r = math.hypot(x - 15.5, y - 15.5)
            if 4 < r < 6 or r < 2 or r < 7.6 and r > 5.5 and math.degrees(math.atan2(y - 15.5, x - 15.5)) % 45 < 22:
                f.set(x, y, BRONZE, 5 if x + y < 31 else 4)
            elif r < 7:
                f.set(x, y, BRONZE, 2)


def concrete(f):
    soft = [(f.rnd.random() * 32, f.rnd.random() * 32, f.rnd.uniform(3, 7)) for _ in range(9)]
    far = lambda a, b: min(abs(a - b), 32 - abs(a - b))
    for y in range(32):
        for x in range(32):
            v = sum(max(0.0, 1 - math.hypot(far(x, a), far(y, b)) / r) for a, b, r in soft)
            f.set(x, y, "andesite", 3 if v + f.rnd.uniform(-0.45, 0.45) < 0.75 else 2)
            if f.rnd.random() < 0.02:
                f.set(x, y, "andesite", 1)
    for q in range(32):
        f.set(q, 31, "andesite", 1)
        f.set(31, q, "andesite", 1)
        f.set(q, 0, "andesite", 4)
        f.set(0, q, "andesite", 4)
    for x, y in ((7, 7), (24, 7), (7, 24), (24, 24)):
        f.rect(x - 1, y - 1, 2, 2, "andesite", 0)
        f.set(x, y, "andesite", 2)


def tread(f):
    for y in range(32):
        for x in range(32):
            u, v = x % 16, y % 16
            f.set(x, y, STEEL, 3 - (f.rnd.random() < 0.12))
            for cx, cy, lean in ((3.5, 3.5, 1), (11.5, 3.5, -1), (3.5, 11.5, -1), (11.5, 11.5, 1)):
                along, over = (u - cx) + lean * (v - cy), (v - cy) - lean * (u - cx)
                if abs(along) <= 4 and abs(over) <= 1.6 - abs(along) / 8:
                    f.set(x, y, STEEL, 6 if over < 0 else 4 if over < 1 else 1)


def white_tiles(f):
    for y in range(32):
        for x in range(32):
            u, v = x % 8, y % 8
            s = ((x // 8) * 5 + (y // 8) * 3) % 4 == 0
            f.set(x, y, WHITE if u < 7 and v < 7 else "steel", (6 if s else 7) - (v == 6 or u == 6) if u < 7 and v < 7 else 2)
            if u == 1 and v in (1, 2):
                f.set(x, y, "rock crystal", 5)


def light_panel(f):
    for y in range(32):
        for x in range(32):
            e = min(x, y, 31 - x, 31 - y)
            f.set(x, y, *((TIN, 6 if x == 0 or y == 0 else 4) if e < 2 else ("rock crystal", 4) if e == 2 else ("rock crystal", 5)))


def circuit_wall(f):
    f.rect(0, 0, 32, 32, "board rich", 1)
    for y in range(32):
        for x in range(32):
            if f.rnd.random() < 0.1:
                f.set(x, y, "board rich", 2)
    trace = ("board rich", 4)
    for y0, path in ((3, (6, 4, -3)), (9, (9, 6, 5)), (14, (4, 8, -4)), (19, (12, 5, 4)), (26, (7, 9, 3))):
        x, y = 0, y0
        for leg in range(3):
            for _ in range(path[0] if leg == 0 else path[1]):
                f.set(x, y, *trace)
                x += 1
            if leg == 0:
                for _ in range(abs(path[2])):
                    f.set(x, y, *trace)
                    x += 1
                    y += 1 if path[2] > 0 else -1
        f.rect(x, y - 1, 3, 3, FOIL, 2)
        f.set(x + 1, y, "board rich", 0)
        f.rect(29, y0, 3, 1, *trace)
        f.rect(27, y0 - 1, 2, 3, FOIL, 2)
    f.rect(17, 11, 9, 7, CHIP, 1)
    f.rect(18, 12, 7, 5, CHIP, 3)
    for x in range(17, 26, 2):
        f.set(x, 10, TIN, 6)
        f.set(x, 18, TIN, 6)
    f.set(19, 13, "foxfire", 4)


def data_floor(f):
    for y in range(32):
        for x in range(32):
            e = min(x % 16, y % 16)
            dot = x % 4 == 2 and y % 4 == 2
            f.set(x, y, CHIP, 0 if e == 0 else 5 if e == 1 and (x % 16 == 1 or y % 16 == 1) else 1 if dot else 3 + (f.rnd.random() < 0.08))
    for x, y in ((0, 0), (16, 16), (0, 16), (16, 0)):
        f.rect(x, y, 1, 1, "cold light", 4)
        f.set(x + 1, y, "cold light", 3)
        f.set(x, y + 1, "cold light", 3)


def padded(f):
    for y in range(32):
        for x in range(32):
            u, v = (x % 16) - 7.5, (y % 16) - 7.5
            r = max(abs(u), abs(v))
            f.set(x, y, WHITE, 3 if r > 7 else 5 - (u + v > 8) + (u + v < -3) + (u + v < -8) + (f.rnd.random() < 0.05))
    for x in (0, 16):
        for y in (0, 16):
            for a in (-1, 0):
                for b in (-1, 0):
                    f.set((x + a) % 32, (y + b) % 32, TIN, 4)


def foil(f):
    """Gold foil: creased, each fold slanting from light to dark, whole across the edges."""
    rnd, n = f.rnd, 32
    seeds = [(rnd.random() * n, rnd.random() * n, rnd.random() * math.tau) for _ in range(22)]
    off = lambda a, b: (a - b + n / 2) % n - n / 2
    for y in range(n):
        for x in range(n):
            _, a, b, way = min((abs(off(x, a)) + abs(off(y, b)), a, b, way) for a, b, way in seeds)
            f.set(x, y, FOIL, max(2, min(7, round(4.2 + 0.55 * (off(x, a) * math.cos(way) + off(y, b) * math.sin(way))))))


def deck(f):
    """Six-sided plates, a line of blue light between some."""
    for y in range(32):
        for x in range(32):
            best = []
            for a in range(-1, 5):
                for b in range(-1, 5):
                    cx, cy = a * 32 / 3 + (16 / 3 if b % 2 else 0), b * 8.0
                    best.append((max(abs(x - cx), abs(x - cx) * 0.5 + abs(y - cy) * 0.866 * 1.155), a % 3, b % 4))
            best.sort()
            gap = best[1][0] - best[0][0]
            lit = (best[0][1] + best[0][2]) % 3 == 0
            f.set(x, y, *(("cold light", 3) if gap < 1 and lit else (CHIP, 1) if gap < 1 else (TIN, 2 + (best[0][1] * 2 + best[0][2]) % 2 + (gap < 2.2) + (f.rnd.random() < 0.07))))


TEXTURES = {
    "thatch": thatch,
    "daub wall": daub,
    "cobblestone": cobbles,
    "red bricks": bricks(CLAY, 3, "fired clay rich", 5),
    "checkered floor": checker("marble", 2, "slate", 1),
    "bronze wall": bronze_wall,
    "concrete": concrete,
    "tread plate": tread,
    "white tiles": white_tiles,
    "light panel": light_panel,
    "circuit wall": circuit_wall,
    "data floor": data_floor,
    "padded wall": padded,
    "gold foil wall": foil,
    "deck plate": deck,
    "regolith bricks": bricks("regolith", 1, "regolith", 0, 16, 8, 0.1, (0, 0, 0, 1)),
}

MODELS = {
    # the camp
    "log seat": ("a split log on two stones, its flat side up", log_seat),
    "stone table": ("a slab of slate on stacked stones, a bowl of berries and a flint knife on it", stone_table),
    "standing torch": ("a pole in a ring of stones, a basket of burning straw on top", standing_torch),
    "clay lamp": ("a small clay bowl of fat, a wick burning in its spout", clay_lamp),
    "clay jar": ("a round-bellied jar with two ears and a painted band", clay_jar),
    "hide rug": ("a deer's hide laid out, a pale stripe down its back", hide_rug),
    "drying rack": ("two forked poles with a bar between, a hide and strips of meat hung to dry", drying_rack),
    "hide screen": ("stitched hides laced between poles, a row of red marks across", hide_screen),
    "cairn": ("flat stones stacked to a point, moss on them", cairn),
    # the steam works
    "bronze railing": ("bronze posts with ball tops, three rails and a wheel in each run", bronze_railing),
    "gas lamp": ("a glass lamp in a bronze cage on a bracket", gas_lamp),
    "turning gears": ("three meshed gears on an iron plate", turning_gears),
    "puffing pipes": ("copper pipes with a red wheel, a dial and a valve that lets off steam", puffing_pipes),
    "globe": ("a globe of the home world in a bronze arc", globe),
    "bronze stool": ("a round leather seat on a bronze screw", bronze_stool),
    "riveted table": ("an iron table edged in bronze, leather on top, a gear under it", riveted_table),
    "iron window": ("nine panes in an iron frame, coloured glass at the edges", iron_window),
    "small beam engine": ("a red beam rocking over a bronze cylinder, a flywheel turning", beam_engine),
    # the electric works
    "red neon tube": ("a red tube of light on a black rail", neon("mandrill red rich", 3, "mandrill red rich")),
    "blue neon tube": ("a blue tube of light on a black rail", neon("cold light", 1, "cold light")),
    "green neon tube": ("a green tube of light on a black rail", neon("foxfire", 1, "foxfire")),
    "shade lamp": ("a green enamel shade on a cord", shade_lamp),
    "warning light": ("an orange lamp with a shade turning round it", warning_light),
    "tesla coil": ("a copper coil under a silver ring that throws sparks", tesla_coil),
    "desk fan": ("a blue fan behind a round grille", desk_fan),
    "radio": ("a brown radio, its dial lit", radio),
    "swivel chair": ("a red chair on five castors", swivel_chair),
    "steel desk": ("a green steel desk with drawers, papers and a mug on it", steel_desk),
    "chain-link fence": ("wire mesh between steel posts", chain_fence),
    "traffic cone": ("an orange cone with two white bands", cone),
    "cable reel table": ("a wooden cable reel stood on end, black cable still on it", reel_table),
    # the computer room
    "server rack": ("a black rack of machines, their lamps blinking", server_rack),
    "hologram globe": ("a globe of blue light turning over a black foot", hologram),
    "wall screen": ("a wide flat screen with a graph on it", wall_screen),
    "console desk": ("a white desk with two lit screens and a keyboard", console_desk),
    "operator chair": ("a black chair on five castors", lambda k: swivel_chair(k, (CHIP, 4), WHITE)),
    "blue light strip": ("a thin line of blue light in a white rail", light_strip("cold light", 1)),
    "violet light strip": ("a thin line of violet light in a white rail", light_strip("amethyst", 1)),
    "cable tray": ("a steel tray of coloured cables hung from the ceiling", cable_tray),
    "office plant": ("long green leaves in a square white pot", office_plant),
    "glass railing": ("clear glass between steel posts", glass_railing),
    # the space base
    "orrery": ("a lit sun with three worlds going round it on gold arms", orrery),
    "porthole": ("a round window in a white wall, bolts round its ring", porthole),
    "flight chair": ("a white shell with blue pads, yellow straps and a stick", flight_chair),
    "plant tube": ("a vine with red fruit in a glass tube under pink light", plant_tube),
    "landing light": ("a white post with yellow bands and a blue lamp", landing_light),
    "moon flag": ("an orange flag with a white cog, held out by a rod", moon_flag),
    "dish antenna": ("a white dish that looks slowly from side to side", dish_antenna),
    "cabin table": ("a white table with a tray and a drinking pouch on it", cabin_table),
}


def texture(name):
    f = Face(32, 32, random.Random(zlib.crc32(name.encode())))
    TEXTURES[name](f)
    im = Image.new("RGBA", (32, 32))
    im.putdata([p + (255,) for row in f.px for p in row])
    im.save(box.ROOT / f"data/textures/{name}.png")
    drafts = box.ROOT / "data/drafts.txt"
    have, line = drafts.read_text(encoding="utf-8"), f"data/textures/{name}.png\n"
    if line not in have:
        drafts.write_text(have + line, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    for n in sys.argv[1:] or [*MODELS, *TEXTURES]:
        if n in TEXTURES:
            texture(n)
            continue
        k = Kit(n, MODELS[n][0])
        k.tool = "tools/decor-models.py"
        MODELS[n][1](k)
        k.write()
        print(n, len(k.boxes), "boxes")
