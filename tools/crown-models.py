"""Draws what stands on the big machines once they are built (data/multiblocks.toml): the steam plant's chimneys, the uranium reactor's dome, the thorium
reactor's salt loop, the fusion reactor's ring of magnets, the Sabatier reactor's columns and the machine works' skylights.

    python tools/crown-models.py [name ...]      # no name: every one below

A machine of many blocks is the painting of its heart, the block with its front, which may reach over the others: 32 px a metre, the heart from (0, 0, 0),
the machine behind it along +z and as far to either side. A front drawn elsewhere is kept (`front`: how many boxes of the file it is), so this can be run again.
A part named "glow fire" is there only while the machine works. The outermost blocks of a roof five wide stay free, for busways and pipes.
"""
import importlib, math, pathlib, sys, tomllib

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
box = importlib.import_module("box-models")
from PIL import Image

ROOT, IRON, STEEL, LEAD, DARK, COPPER = box.ROOT, box.IRON, box.STEEL, box.LEAD, box.DARK, box.COPPER
PALE, BRONZE, frame = "alumina rich", "bronze rich", box.frame


def front(k, name, n):
    """The first `n` boxes of the model as it is on disk, with their paint."""
    t = tomllib.loads((ROOT / f"data/models/{name}.toml").read_text(encoding="utf-8"))
    sheet = Image.open(ROOT / f"data/models/{name}.png").convert("RGBA")
    for b in t["part"][0]["boxes"][:n]:
        (sx, sy, sz), (u, v) = b["size"], b["uv"]
        k.boxes.append((b["at"], b["size"], b.get("turn"), sheet.crop((u, v, u + 2 * (sx + sz), v + sy + sz))))
        k.parts.append(k.part)


def lit(k, boxes):
    """The panes of the front that shine while it works: each again, a hair before itself."""
    for i in boxes:
        (x, y, z), size, turn, net = k.boxes[i]
        k.boxes.append(((x, y, z - 0.12), size, turn, net))
        k.parts.append("glow fire")


def same(k, at, size, turns, ramp, i, rust=0.0, **marks):
    """One painting set down several times: at each of `at`, turned as `turns` says."""
    first = len(k.boxes)
    k.box(at[0], size, ramp, i, rust, turn=turns[0], **marks)
    for p, t in list(zip(at, turns))[1:]:
        k.boxes.append((p, size, t, k.boxes[first][3]))
        k.parts.append(k.part)


def drum(k, at, high, wide, ramp, i, n=4, rust=0.0, **marks):
    """An upright round thing with its foot's middle at `at`: `n` slabs of one painting, so that a wide one stays a small picture."""
    slab = max(2, round(wide * math.tan(math.pi / (2 * n))))
    x, y, z = at
    ps = [(x - wide / 2, y + q * 0.015, z - slab / 2) for q in range(n)]
    same(k, ps, (wide, high, slab), [(0.0, 180.0 * q / n, 0.0) if q else None for q in range(n)], ramp, i, rust, **marks)


def ring(k, middle, r, n, size, ramp, i, rust=0.0, off=0.0, **marks):
    """`n` boxes round `middle` (their feet at its height), each with its depth (z) along the radius."""
    x, y, z = middle
    sx, sy, sz = size
    ps, ts = [], []
    for q in range(n):
        a = 360.0 * (q + off) / n
        ps.append((x + r * math.sin(math.radians(a)) - sx / 2, y, z + r * math.cos(math.radians(a)) - sz / 2))
        ts.append((0.0, a, 0.0) if a else None)
    same(k, ps, size, ts, ramp, i, rust, **marks)


def bands(every, ramp, i, first=2):
    return lambda f: [f.rect(0, y, f.w, 1, ramp, i) for y in range(first, f.h, every)]


def state(points, effects=(), light=None, sound=None):
    """The `working` state and its points (px)."""
    s = '\n[[state]]\nname = "working"\n'
    if effects:
        s += "effects = [" + ", ".join(f'{{ effect = "{e}", point = "{p}" }}' for e, p in effects) + "]\n"
    if light:
        s += f'light = {{ point = "{light[0]}", colour = "{light[1]}", strength = {light[2]} }}\n'
    s += f'sound = "{sound}"\n'
    for n, at in points.items():
        s += f'\n[[point]]\nname = "{n}"\npart = "body"\nat = {[round(v / 4, 3) for v in at]}\n'
    return s


def steam_plant(k):
    # two riveted chimneys at the back, the boiler drum lying before them, a steam pipe to the turbine hall's vent
    box.steam(True)(k)
    lit(k, range(2, 6))
    top = 96
    for x in (-10, 42):
        drum(k, (x, top, 106), 6, 30, DARK, 3, 4, 0.03)
        drum(k, (x, top + 5, 106), 74, 20, IRON, 3, 4, 0.03, side=lambda f: (bands(18, IRON, 1, 8)(f), bands(18, IRON, 5, 9)(f), f.rect(0, 5, f.w, 7, "red petal rich", 2)))
        drum(k, (x, top + 78, 106), 5, 24, DARK, 3, 4, top=lambda f: f.rect(3, 0, f.w - 6, f.h, DARK, 0))
    k.box((-6, top + 40, 104), (44, 3, 4), IRON, 4)
    # the drum in its saddles
    for z in (22, 66):
        k.box((-2, top, z), (36, 9, 8), DARK, 3)
    k.drum((16, top + 20, 12), (74, 28), "z", STEEL, 3, 4, 0.02, side=lambda f: f.seams(18, STEEL, 1))
    k.drum((16, top + 20, 10), (78, 14), "z", COPPER, 2, 4)
    k.box((13, top + 33, 30), (6, 12, 6), COPPER, 2, side=bands(6, BRONZE, 4))
    k.box((13, top + 39, 36), (6, 6, 46), COPPER, 2, side=lambda f: f.seams(14, BRONZE, 4))
    k.box((13, top + 1, 82), (6, 44, 6), COPPER, 2, side=bands(11, BRONZE, 4))
    k.box((10, top + 33.5, 56), (12, 5, 12), "red petal rich", 2, 0.02)
    k.tail = state({"left": (-10, 180, 106), "right": (42, 180, 106), "vent": (16, 138, 62), "door": (12, 24, -6)}, [("smoke", "left"), ("smoke", "right"), ("steam", "vent")], ("door", "ember glow", 0.8), "turbine.spin")


def uranium(k):
    # a pale dome on a lead ring, eight ribs over it, thick glass round its foot that is blue while it runs
    box.reactor(True)(k)
    lit(k, (17, 18))
    x, y, z = 16, 128, 80
    drum(k, (x, y, z), 9, 100, LEAD, 2, 6, side=lambda f: f.stripes(0, 1, f.w, 3))
    drum(k, (x, y + 8.6, z), 12, 92, PALE, 3, 6, 0.004)
    for w, h, up in ((84, 10, 20), (72, 8, 29), (56, 7, 36), (38, 5, 42)):
        drum(k, (x, y + up, z), h, w, PALE, 3, 6, 0.004)
    drum(k, (x, y + 46.6, z), 4, 20, LEAD, 3, 4)
    drum(k, (x, y + 50, z), 6, 9, STEEL, 4, 4)
    ring(k, (x, y + 8, z), 45, 12, (5, 14, 4), LEAD, 3, off=0.5)
    ring(k, (x, y + 11, z), 45.6, 12, (12, 6, 2), LEAD, 1)
    k.part = "glow fire"
    ring(k, (x, y + 12, z), 46.4, 12, (10, 4, 2), "indigo rich", 6)
    k.part = "body"
    k.tail = state({"slits": (16, 16, -8)}, light=("slits", "blue lamp", 0.8), sound="reactor.hum")


def thorium(k):
    # its lid of plugs, and the loop its molten salt runs round: out hot by one tank, back by the other
    lit(k, range(6, 10))
    x, y, z = 16, 96, 48
    drum(k, (x, y, z), 7, 62, DARK, 3, 5, side=lambda f: f.stripes(0, 1, f.w, 4))
    drum(k, (x, y + 6.6, z), 5, 50, STEEL, 3, 5)
    drum(k, (x, y + 11, z), 14, 14, LEAD, 3, 4, side=bands(5, LEAD, 1))
    drum(k, (x, y + 24.6, z), 3, 18, STEEL, 4, 4)
    ring(k, (x, y + 11, z), 17, 8, (6, 5, 6), LEAD, 3)
    k.part = "glow fire"
    ring(k, (x, y + 11, z), 17, 8, (3, 2, 9), "ember rich", 5, off=0.5)
    k.part = "body"
    for s in (-1, 1):
        a = x + s * 38
        k.box((a - 9, y, z - 9), (18, 4, 18), DARK, 2)
        drum(k, (a, y + 3.6, z), 40, 16, STEEL, 3, 4, 0.01, side=lambda f: (bands(12, STEEL, 1, 6)(f), bands(12, STEEL, 5, 7)(f)))
        drum(k, (a, y + 43, z), 4, 11, DARK, 3, 4)
        for up in (17.5, 34):
            k.box((min(a, x + s * 6), y + up if up < 20 else y + 27, z - 2.5), (32, 5, 5), COPPER, 2, side=lambda f: f.seams(9, BRONZE, 4))
    k.tail = state({"port": (16, 17, -6)}, light=("port", "lamp", 0.8), sound="reactor.hum")


def fusion(k):
    # a ring of twelve magnets, each a D of copper in a steel case; between them the ring they hold, lit from within while it burns
    lit(k, range(6, 10))
    x, y, z = 16, 96, 80
    drum(k, (x, y, z), 5, 90, DARK, 3, 6, side=lambda f: f.stripes(0, 0, f.w, 5))
    ring(k, (x, y + 11, z), 33, 12, (19, 16, 18), STEEL, 4, off=0.5, side=lambda f: (f.rect(0, 5, f.w, 6, DARK, 1), f.rect(0, 0, f.w, 1, STEEL, 6)))
    k.part = "glow fire"
    ring(k, (x, y + 17, z), 33, 12, (14, 4, 19), "blue lamp", 3, off=0.5)
    k.part = "body"
    ring(k, (x, y + 4, z), 34, 12, (7, 30, 32), PALE, 3, 0.004, left=lambda f: f.frame(COPPER, 2, 4, False), right=lambda f: f.frame(COPPER, 2, 4, False))
    ring(k, (x, y + 8, z), 34, 12, (4, 23, 34), COPPER, 2)
    drum(k, (x, y + 4, z), 38, 30, STEEL, 3, 5, side=bands(5, COPPER, 2, 3))
    drum(k, (x, y + 41.6, z), 5, 36, LEAD, 3, 5)
    drum(k, (x, y + 46, z), 6, 12, "indigo rich", 3, 4)
    k.tail = state({"port": (16, 17, -6)}, light=("port", "blue lamp light", 1.2), sound="fusion.hum")


def sabatier_front(lit):
    # a pale front: two round glasses, blue for the oxygen and green for the methane, a dial, a valve and the pipes they stand on
    def draw(k):
        k.box((0, 0, 0), (32, 32, 32), PALE, 2, 0.01, every=frame(IRON, 4))
        for x, ramp in ((9.5, "indigo rich"), (22.5, "glaze green rich")):
            k.drum((x, 19, -1.6), (2, 11), "z", BRONZE, 4, 4)
            k.drum((x, 19, -2.2), (1, 7), "z", ramp, 5 if lit else 1, 4)
            k.box((x - 1.5, 2, -2.4), (3, 12, 3), COPPER, 2, side=bands(5, BRONZE, 4))
            k.box((x - 1.5, 25, -2.4), (3, 6, 3), COPPER, 2)
        box.dial(k, 13, 9.6, -1.8, 6)
        k.box((12.6, 3, -1.8), (7, 5, 2), DARK, 2)
        for q, ramp in enumerate(("glaze green rich", "yellow petal rich")):
            box.lamp(k, 13.4 + q * 3, 4.5, -2.4, ramp, (6 if lit else 1, 4)[q])
        k.box((12, 28, -1.2), (8, 2, 1), "red petal rich" if not lit else "glaze green rich", 3)
    return draw


def sabatier(k):
    # over its roof of air intakes: two reaction columns wound with copper, their pipes to a white methane tank and a blue oxygen tank
    sabatier_front(True)(k)
    lit(k, [i for i, b in enumerate(k.boxes) if tuple(b[1][:2]) == (7, 3)])
    y = 96
    for x in (-12, 44):
        k.box((x - 11, y, 63), (22, 4, 22), DARK, 2)
        drum(k, (x, y + 3.6, 74), 58, 15, STEEL, 4, 4, 0.01, side=lambda f: (bands(6, COPPER, 2, 14)(f), bands(6, COPPER, 1, 15)(f), f.rect(0, 0, f.w, 9, PALE, 4)))
        drum(k, (x, y + 61, 74), 4, 19, IRON, 3, 4)
        drum(k, (x, y + 64.6, 74), 6, 8, COPPER, 2, 4)
    k.box((-10, y + 54, 72), (52, 4, 4), COPPER, 2, side=lambda f: f.seams(12, BRONZE, 4))
    k.box((14, y + 24, 72), (4, 31, 4), COPPER, 2, side=bands(9, BRONZE, 4))
    for x, ramp, i in ((0, PALE, 4), (32, "indigo rich", 3)):
        for z in (18, 50):
            k.box((x - 9, y, z), (18, 6, 4), DARK, 3)
        k.drum((x, y + 14, 12), (48, 20), "z", ramp, i, 4, 0.004, side=lambda f: (f.rect(6, 0, 2, f.h, IRON, 3), f.rect(f.w - 8, 0, 2, f.h, IRON, 3)))
        k.box((x - 2, y + 22, 40), (4, 5, 34), COPPER, 2, side=lambda f: f.seams(11, BRONZE, 4))
    k.box((-2, y + 22, 70), (36, 5, 4), COPPER, 2)
    k.tail = state({"left": (-12, 168, 74), "right": (44, 168, 74), "glass": (16, 19, -6)}, [("steam wisp", "left"), ("steam wisp", "right")], ("glass", "blue lamp", 0.6), "furnace.burn")


def works(k):
    # a sawtooth roof: three slopes of plate, each with a row of panes that light up while it works, a vent on the ridge
    lit(k, (2,))
    y = 64
    for q in range(3):
        z = 2 + q * 31
        k.box((-30, y, z), (92, 18, 3), IRON, 3, 0.02, front=lambda f: (f.frame(IRON, 4, 2), [f.rect(5 + p * 14, 4, 12, 10, "indigo rich", 2) for p in range(6)]))
        k.box((-30, y + 8, z - 0.6), (92, 3, 32), DARK, 4, 0.02, turn=(30.0, 0.0, 0.0), top=lambda f: f.seams(12, DARK, 2))
        for x in (-30, 59):
            k.box((x, y, z + 2), (3, 9, 25), IRON, 3)
        k.part = "glow fire"
        for p in range(6):
            k.box((-25 + p * 14, y + 4, z - 0.6), (12, 10, 1), "ember rich", 6, front=lambda f: (f.rect(0, 0, f.w, f.h, "yellow petal rich", 5), f.rect(5, 0, 1, f.h, IRON, 2), f.rect(0, 5, f.w, 1, IRON, 2)))
        k.part = "body"
    k.tail = state({}, sound="lathe.cut")


CROWNS = {
    "steam plant": ("a riveted front with its fire in; two chimneys and the boiler drum on its roof", 0, steam_plant),
    "uranium reactor": ("a pale lead-edged front with a round plug; a dome on its roof", 0, uranium),
    "thorium reactor": ("a casing with a round port, glowing; a lid of plugs and its salt loop on the roof", 17, thorium),
    "fusion reactor": ("a casing with a round port, glowing; a ring of twelve magnets on the roof", 17, fusion),
    "sabatier reactor interface": ("a pale front: two round glasses, a dial, copper pipes", 0, sabatier_front(False)),
    "sabatier reactor": ("the same lit; two reaction columns and two tanks on its roof", 0, sabatier),
    "machine works": ("its front, and a sawtooth roof of skylights", 8, works),
}

if __name__ == "__main__":
    for n in sys.argv[1:] or CROWNS:
        what, boxes, draw = CROWNS[n]
        k = box.Kit(n, what)
        k.tool = "tools/crown-models.py"
        if boxes != 0:
            front(k, n, boxes)
        draw(k)
        k.write()
        print(n, len(k.boxes), "boxes")
