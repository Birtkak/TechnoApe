"""Draws what grows in caves (data/models/*.toml and .png: dripstone, crystals, glowing fungus) with tools/box-models.py's kit.

    python tools/cave-models.py [name ...]      # draws them, adds them to data/drafts.txt; no name: every one below

Each is drawn standing on a floor; data/clutter.toml's `cave` table hangs it from a roof or stands it out of a wall.
"""
import importlib.util, math, pathlib, sys

spec = importlib.util.spec_from_file_location("box_models", pathlib.Path(__file__).with_name("box-models.py"))
box = importlib.util.module_from_spec(spec)
spec.loader.exec_module(box)


def shard(k, foot, tilt, way, long, wide, ramp, i, **marks):
    """A box `long` px from `foot`, leaning `tilt` degrees toward `way`; its middle."""
    a, b = math.radians(tilt), math.radians(way)
    d = (math.sin(a) * math.sin(b), math.cos(a), math.sin(a) * math.cos(b))
    mid = [f + c * long / 2 for f, c in zip(foot, d)]
    k.box((mid[0] - wide / 2, mid[1] - long / 2, mid[2] - wide / 2), (wide, long, wide), ramp, i, turn=(tilt, way, 0.0), **marks)
    return [f + c * long for f, c in zip(foot, d)]


def spire(k, x, z, parts, ramp, i):
    """Dripstone: one length on another, each narrower and turned a little; `parts`: (length, width) from the foot."""
    y = 0
    for n, (h, w) in enumerate(parts):
        turn = k.rnd.uniform(0, 90)
        # (round: two blocks across each other, one a hair higher, as two tops in one plane flicker)
        for a, b in ((w, round(w * 0.62)), (round(w * 0.62), w)) if w > 3 else ((w, w),):
            k.box((x - a / 2, y + 0.017 * (a < b), z - b / 2), (a, h, b), ramp, i - (n == 0) + (n % 2), turn=(0.0, turn, 0.0))
        y += h - 1


def crystals(ramp, n, longest, spread):
    """A cluster: a tall shard in the middle, shorter ones leaning out round it, small ones at the foot. Each is cloudy at its root and clear
    above, a side to the light and a side away from it, with the steps it grew by, a streak of light down it and a point cut slantwise."""
    def draw(k):
        rnd = k.rnd

        def facets():
            """A shard's painter: its four sides in turn differ."""
            sides, seen = rnd.sample((2, 3, 3, 4), 4), [0]

            def paint(f):
                shade = sides[seen[0] % 4]
                seen[0] += 1
                steps = {y for y in range(2, f.h - 1) if rnd.random() < 0.09}
                streak, down = rnd.randrange(1, max(2, f.w - 1)), rnd.randrange(3, 6)
                for y in range(f.h):
                    root = y / max(1, f.h - 1)
                    for x in range(f.w):
                        c = shade - (root > 0.6) - (root > 0.84) + (root < 0.2)
                        if y in steps:
                            c -= 1
                        elif y - 1 in steps:
                            c += 1
                        elif f.w > 4 and x == (streak + y // down) % f.w and 0.08 < root < 0.7:
                            c = shade + 2
                        if f.w > 2:
                            c += (x == 0) - (x == f.w - 1)
                        f.set(x, y, ramp, max(1 if root < 0.84 else 0, c))
            return paint

        def one(foot, tilt, way, long, wide):
            lid = lambda f: f.rect(0, 0, f.w, f.h, ramp, 5)
            top = shard(k, foot, tilt, way, long, wide, ramp, 3, side=facets(), top=lid)
            back = lambda by: [t - by * (t - f) / long for t, f in zip(top, foot)]
            if wide > 3:
                # (the point in two steps, the upper out of the middle: cut slantwise)
                neck = shard(k, back(0.4), tilt, way, 2, wide - 2, ramp, 4, side=lambda f: f.rect(0, 0, f.w, f.h, ramp, 4), top=lid) if wide > 4 else top
                d = rnd.uniform(-0.5, 0.5)
                tip = [neck[0] + d - 0.4 * (top[0] - foot[0]) / long, neck[1] - 0.4 * (top[1] - foot[1]) / long, neck[2] - d - 0.4 * (top[2] - foot[2]) / long]
                shard(k, tip, tilt, way, 2 if wide > 4 else 3, 2, ramp, 5, every=lid)
            elif wide > 2:
                # (none on the small ones: every still model of the game shares one table of faces, `Still`)
                shard(k, back(0.4), tilt, way, 2, 1, ramp, 5, every=lid)

        turn = rnd.uniform(0, 360)
        for q in range(n):
            way = turn + q * 360 / max(1, n - 1) + rnd.uniform(-18, 18)
            tilt = rnd.uniform(0, 8) if q == 0 else rnd.uniform(18, spread)
            long = longest if q == 0 else round(longest * rnd.uniform(0.4, 0.8))
            wide = (6 if longest > 25 else 5) if q == 0 else rnd.choice((3, 4, 4))
            r = 0 if q == 0 else rnd.uniform(2, 5)
            one((16 + r * math.sin(math.radians(way)), 0.6, 16 + r * math.cos(math.radians(way))), tilt, way, long, wide)
        # the small ones that began late
        for q in range(2):
            way = turn + 50 + q * 180 + rnd.uniform(-25, 25)
            r = rnd.uniform(3.5, 5.5)
            one((16 + r * math.sin(math.radians(way)), 0.3, 16 + r * math.cos(math.radians(way))), rnd.uniform(10, 40), way, rnd.randrange(3, 6), 2)
    return draw


GLOW, STEM = "foxfire", "limestone"


def cap(k, x, y, z, w, i=3):
    """A glowing cap: a lit crown on a wider rim, its gills the brightest."""
    a = k.rnd.uniform(0, 90)
    spots = lambda f: [f.set(k.rnd.randrange(f.w), k.rnd.randrange(f.h), GLOW, 5) for _ in range(max(1, f.w * f.h // 14))]
    k.box((x - w / 2, y, z - w / 2), (w, 2, w), GLOW, i, turn=(0.0, a, 0.0), foot=lambda f: f.rect(0, 0, f.w, f.h, GLOW, 5))
    v = w - 2
    k.box((x - v / 2, y + 1.8, z - v / 2), (v, 2 if w > 6 else 1, v), GLOW, i, turn=(0.0, a + 45, 0.0), top=spots)


def toadstools(places):
    """(x, z, height, cap's width) each."""
    def draw(k):
        for x, z, h, w in places:
            t = 3 if w > 9 else 2 if w > 4 else 1
            k.box((x - t / 2, 0, z - t / 2), (t, h + 1, t), STEM, 3, side=lambda f: f.rect(0, 0, f.w, 2, GLOW, 2))
            cap(k, x, h, z, w)
    return draw


def bracket(k):
    """Shelves out of the wall on the +x side, one over another."""
    for y, z, w, out in ((3, 13, 13, 8), (10, 18, 10, 7), (17, 12, 8, 5)):
        for q, (a, b) in enumerate(((w, out - 2), (w - 4, out))):
            k.box((32 - b - q * 0.15, y + q * 0.15, z - a / 2 + 2), (b, 2, a), GLOW, 3 - q % 2, foot=lambda f: f.rect(0, 0, f.w, f.h, GLOW, 5), top=lambda f: f.rect(0, 0, f.w, f.h, GLOW, 2) or f.rect(0, 0, 1, f.h, GLOW, 4))


LIME, LAVA, ICE, TAR = ("limestone", 3), ("basalt", 3), ("ice", 3), ("soot crust", 2)


def drips(rock, *spires):
    return lambda k: [spire(k, x, z, parts, *rock) for x, z, parts in spires]


MODELS = {
    "stalactite": ("dripstone from a roof, drawn standing", drips(LIME, (16, 15, ((6, 8), (9, 6), (9, 4), (8, 2))), (9, 20, ((4, 5), (6, 3), (5, 2))))),
    "stalactite.1": ("three thin ones", drips(LIME, (12, 12, ((5, 5), (8, 3), (9, 2))), (20, 14, ((4, 5), (6, 3), (4, 1))), (15, 22, ((3, 4), (5, 2), (4, 1))))),
    "stalactite.2": ("one and a stub", drips(LIME, (17, 17, ((5, 9), (7, 7), (6, 5), (5, 3), (4, 1))), (8, 10, ((4, 5), (4, 3))))),
    "long stalactite": ("dripstone nearly two metres long, drawn standing", drips(LIME, (16, 16, ((8, 13), (11, 10), (13, 8), (12, 6), (11, 4), (9, 2))), (7, 11, ((6, 6), (9, 4), (8, 2))), (24, 22, ((5, 5), (7, 3), (6, 2))))),
    "long stalactite.1": ("two side by side", drips(LIME, (11, 17, ((7, 10), (12, 8), (12, 6), (11, 4), (10, 2))), (22, 14, ((7, 9), (9, 6), (9, 4), (8, 2))))),
    "stalagmite": ("dripstone built up under a drip", drips(LIME, (16, 16, ((4, 11), (6, 8), (7, 6), (5, 4))), (24, 11, ((4, 5), (4, 3))))),
    "stalagmite.1": ("a low one", drips(LIME, (15, 17, ((3, 12), (4, 8), (3, 5))), (25, 23, ((3, 5), (3, 3))))),
    "stalagmite.2": ("a tall one", drips(LIME, (17, 15, ((5, 12), (8, 9), (9, 7), (8, 5), (6, 3))), (7, 21, ((4, 6), (5, 4), (3, 2))))),
    "lava drip": ("drops of lava that set as they hung, drawn standing", drips(LAVA, (15, 15, ((4, 7), (5, 4), (5, 3))), (23, 20, ((3, 5), (4, 2))), (9, 23, ((3, 4), (5, 2))))),
    "lava drip.1": ("a longer one", drips(LAVA, (17, 14, ((4, 8), (7, 5), (6, 3), (4, 2))), (8, 19, ((3, 5), (4, 3))))),
    "glowing fungus": ("small toadstools that glow", toadstools(((13, 13, 7, 7), (20, 18, 4, 5), (11, 21, 3, 4), (22, 10, 3, 3)))),
    "glowing fungus.1": ("small toadstools that glow", toadstools(((18, 15, 9, 6), (11, 11, 5, 5), (12, 21, 3, 4), (24, 23, 2, 3)))),
    "glowing fungus.2": ("small toadstools that glow", toadstools(((15, 18, 5, 8), (22, 12, 3, 4), (8, 12, 3, 3)))),
    "great glowing fungus": ("the heart of a glowing patch", toadstools(((16, 16, 22, 17), (26, 22, 11, 9), (6, 11, 8, 8), (10, 26, 4, 5), (25, 7, 5, 5)))),
    "bracket fungus": ("glowing shelves on a wall", bracket),
}
for name, ramp in (("amethyst", "amethyst"), ("quartz", "rock crystal"), ("calcite", "honey calcite"), ("olivine", "olivine")):
    MODELS[f"{name} crystals"] = (f"a cluster of {name}", crystals(ramp, 6, 19, 48))
    MODELS[f"{name} crystals.1"] = (f"a low, wide cluster of {name}", crystals(ramp, 7, 13, 62))

# the other worlds': what their rock and ice grow in the dark
for name, ramp, n, longest, spread in (("spinel", "spinel", 7, 13, 58), ("sulfur", "sulfur", 7, 17, 55), ("frost", "frost", 9, 14, 66), ("soda", "white soda", 8, 12, 60), ("tholin", "red tholin", 6, 15, 50), ("galena", "galena", 6, 9, 40)):
    MODELS[f"{name} crystals"] = (f"a cluster of {name}", crystals(ramp, n, longest, spread))
    MODELS[f"{name} crystals.1"] = (f"another cluster of {name}", crystals(ramp, n - 1, round(longest * 0.75), spread + 10))
MODELS |= {
    "gypsum crystals": ("blades of clear gypsum", crystals("gypsum", 6, 24, 40)),
    "gypsum crystals.1": ("lower blades of gypsum", crystals("gypsum", 7, 18, 58)),
    "great gypsum crystals": ("blades of gypsum as long as a man", crystals("gypsum", 5, 58, 30)),
    "great gypsum crystals.1": ("leaning blades of gypsum", crystals("gypsum", 6, 48, 44)),
    "glowing ice": ("shards of ice that give light", crystals("cold light", 7, 11, 60)),
    "glowing ice.1": ("shards of ice that give light", crystals("cold light", 5, 8, 66)),
    "great glowing ice": ("the heart of a patch of glowing ice", crystals("cold light", 8, 27, 46)),
    "ember crust": ("lava that glows through the cracks of its skin", crystals("ember glow", 7, 7, 72)),
    "ember crust.1": ("lava that glows through the cracks of its skin", crystals("ember glow", 5, 6, 76)),
    "great ember crust": ("a mouth where the heat comes up", crystals("ember glow", 9, 15, 62)),
    "icicle": ("an icicle, drawn standing", drips(ICE, (16, 15, ((6, 5), (8, 4), (8, 3), (6, 1))), (9, 20, ((4, 3), (6, 2), (5, 1))), (23, 11, ((3, 3), (5, 2))))),
    "icicle.1": ("thin ones", drips(ICE, (12, 12, ((5, 3), (9, 2), (8, 1))), (20, 14, ((4, 4), (8, 3), (7, 2), (5, 1))), (15, 23, ((3, 3), (6, 1))))),
    "long icicle": ("an icicle nearly two metres long, drawn standing", drips(ICE, (16, 16, ((8, 8), (12, 6), (13, 5), (12, 3), (12, 2))), (7, 11, ((6, 4), (10, 3), (9, 1))), (24, 22, ((5, 4), (9, 2), (8, 1))))),
    "tar drip": ("tar that hangs in drops, drawn standing", drips(TAR, (15, 15, ((4, 6), (7, 4), (8, 2), (4, 4))), (23, 20, ((3, 5), (6, 2), (3, 3))), (9, 23, ((3, 4), (7, 2))))),
    "tar drip.1": ("longer drops", drips(TAR, (17, 14, ((4, 7), (9, 4), (9, 2), (5, 5))), (8, 19, ((3, 5), (6, 2), (3, 3))))),
}


if __name__ == "__main__":
    for n in sys.argv[1:] or MODELS:
        k = box.Kit(n, MODELS[n][0])
        MODELS[n][1](k)
        k.tool = "tools/cave-models.py"
        k.write()
        print(n, len(k.boxes), "boxes")
