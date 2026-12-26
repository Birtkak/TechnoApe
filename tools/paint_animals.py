"""Draws the animals of data/models (boar to reef fish): painted boxes at 32 px a metre before
their row's `scale`, palette colours only, in the same way as the apes (paint_figures.py).

    python tools/paint_animals.py [name ...]      # no name: all

An animal is a list of boxes round the middle between its feet, in pixels: x to its left, y up, z ahead (a crab goes sideways,
so its face is to its left). Its parts are the ones its row in data/creatures.toml names.
"""
import math, sys
import paint_figures as pf
from paint_figures import Ape, art, between, chance, near, noise, pick, SIDES

TOP = '''# An animal (Claude's, listed in data/drafts.txt), drawn by tools/paint_animals.py: its parts for its row
# of data/creatures.toml, facing +z. Format: docs/design/studio-tools.md "Models".
# Painted boxes at 32 px a metre (ADR 0116); the voxels stay empty.
'''


class Beast(Ape):
    top = TOP

    def __init__(self):
        self.parts, self.seed = {}, 0

    def tuck(self):
        pass

    def legs(self, x, front, back, hip, knee, w, d, coat, shin, hoof=None, thigh=(1, 1)):
        """Four legs with a knee each: `x` out from the middle, at `front` and `back` along it; `thigh`: how much wider and
        deeper the hind thighs are."""
        x += .13
        for e, z in (("f", front + .13), ("b", back + .13)):
            for s, m in SIDES:
                leg, low = f"leg_{e}{s}", f"shin_{e}{s}"
                # (a hair off the body's own planes, or the two paintings fight)
                self.part(leg, "body", (m * x, hip, z))
                self.part(low, leg, (m * x, knee, z))
                tw, td = (w + thigh[0], d + thigh[1]) if e == "b" else (w, d)
                self.box(leg, m * x, knee - .5, z, tw, math.ceil(hip - knee) + 3, td, coat)
                self.box(low, m * x, 0, z, w - 1, math.floor(knee) + 1, d - 1, shin)
                if hoof:
                    self.box(low, m * x, 0, z + .3, w, 2, d, flat(hoof))

    def bird(self, hip, x, z, leg, wing, wing_at, foot=(3, 4)):
        """Two thin legs with feet, and two wings folded along the body: `wing` (thick, high, long) painted by `wing_at` =
        (out, top, front, painter)."""
        out, top, ahead, coat = wing_at
        for s, m in SIDES:
            self.part("leg_" + s, "body", (m * x, hip, z))
            self.box("leg_" + s, m * x, 0, z, 1, hip + 1, 1, flat(leg))
            self.box("leg_" + s, m * x, 0, z + 1, foot[0], 1, foot[1], flat(leg))
        for s, m in SIDES:
            self.part("wing_" + s, "body", (m * out, top, ahead))
            self.box("wing_" + s, m * (out + wing[0] / 2 - .5), top - wing[1], ahead - wing[2] / 2, *wing, coat)


def coat(ramp, base=3.6, rough=1.0, clump=(2.2, 3.4), belly=None, under=0):
    """Hair or feathers: lighter above, a strand here and there; under height `under` the ramp `belly`."""
    def f(face, u, v, w, h, at, seed):
        x, y, z = at
        a, b = z if face[1] == "x" else x, z if face[1] == "y" else y
        n = noise(a / clump[1] + seed * 7.3, b / clump[0] + 40) - .5
        r = chance(seed, face, math.floor(u), math.floor(v))
        k = base + rough * (n * 2.2 + (.8 if r > .86 else -.8 if r < .13 else 0)) + {"+y": .9, "-y": -1.5}.get(face, 0)
        if face[1] != "y":
            k -= .8 * (v == h - 1 and h > 3)
        return pick(belly if belly and y < under + 1.6 * n else ramp, k)
    return f


def flat(ramp, base=3.5):
    return lambda face, u, v, w, h, at, seed: pick(ramp, base + {"+y": .8, "-y": -1.2}.get(face, 0) + (chance(seed, face, u, v) - .5) * 1.2)


def put(c, *spots):
    """A face's own painter: colour `c` at these pixels."""
    return lambda u, v, w, h: c if (u, v) in spots else None


BLACK, WHITE = between((14, 13, 15), (70, 66, 68)), between((168, 164, 158), (250, 248, 242))
EYE, SHINE = near((16, 13, 12)), near((236, 236, 230))
HORN, HOOF = between((58, 50, 42), (168, 150, 122)), between((26, 22, 20), (84, 74, 64))
ORANGE, YELLOW = between((150, 66, 12), (250, 160, 60)), between((150, 104, 12), (252, 214, 80))


def eyes(a, part, x, y, z, ring=None):
    """An eye on each side of the head: a pixel deep, dark with a glint."""
    for s, m in SIDES:
        a.box(part, m * x, y, z, 1, 2, 2, lambda f, u, v, w, h, at, seed: SHINE if f[1] == "x" and v == 0 and at[2] > z else EYE)


def ears(a, part, x, y, z, w, h, d, paint, out=30, back=0):
    for s, m in SIDES:
        a.box(part, m * x, y, z, w, h, d, paint, turn=(-back, 0, m * -out))


def goat():
    """Grown: a deep body on long legs, a small head on a long neck, horns swept back over it and a beard."""
    C, D = between((116, 104, 92), (240, 232, 216)), between((52, 42, 36), (132, 112, 94))
    F, S = coat(C, 4.4), coat(D, 3)
    a = Beast()
    a.part("body", "", (0, 18, 0))
    a.box("body", 0, 16, -3, 10, 12, 20, coat(C, 4.4, belly=D, under=17.6))
    a.box("body", 0, 14.6, 8, 11, 14, 9, coat(C, 4.4, belly=D, under=16.6))
    a.box("body", 0, 13.2, 9, 7, 2, 6, coat(C, 3.2, rough=1.5))
    a.box("body", 0, 27.6, -1, 3, 2, 22, S)
    a.part("neck", "body", (0, 26, 11))
    a.box("neck", 0, 24, 13, 6, 13, 7, F, turn=(30, 0, 0))
    a.box("neck", 0, 22, 14.6, 4, 9, 4, coat(C, 3.4, rough=1.5), turn=(18, 0, 0))
    a.part("head", "neck", (0, 35, 17))
    a.box("head", 0, 33.4, 19, 5, 6, 6, F)
    a.box("head", 0, 32.6, 24.4, 4, 4, 6, coat(C, 3.8), marks={"+z": art(["    ", "n  n", "    ", " mm "], {"n": D[1], "m": D[2]})})
    a.box("head", 0, 26.6, 23, 2, 7, 2, S, turn=(8, 0, 0))
    for s, m in SIDES:  # (long and narrow: big round eyes make a kid)
        a.box("head", m * 2.4, 36.6, 20.4, 1, 1, 2, flat(BLACK, 1))
    ears(a, "head", 4.2, 35.6, 17.6, 4, 2, 2, S, out=22)
    for s, m in SIDES:
        a.box("head", m * 1.6, 38.4, 18.6, 2, 7, 3, flat(HORN, 4), turn=(-22, 0, m * -8))
        a.box("head", m * 2.5, 43.6, 14.6, 2, 7, 3, flat(HORN, 3.4), turn=(-58, 0, m * -8))
        a.box("head", m * 3.3, 44.6, 9.4, 2, 6, 2, flat(HORN, 2.8), turn=(-98, 0, m * -8))
        a.box("head", m * 3.7, 41.2, 6, 1, 5, 2, flat(HORN, 2.2), turn=(-142, 0, m * -8))
    a.legs(3.1, 8, -9, 17, 9, 4, 4, F, S, HOOF, thigh=(1, 3))
    a.part("tail", "body", (0, 27, -13))
    a.box("tail", 0, 26, -14, 3, 6, 2, S, turn=(-34, 0, 0))
    return a


def bison():
    C, M = between((58, 38, 24), (150, 106, 68)), between((24, 16, 12), (92, 62, 42))
    F, W = coat(C, 3.8), coat(M, 3.4, rough=1.5, clump=(3.4, 1.8))
    a = Beast()
    a.part("body", "", (0, 13, 0))
    a.box("body", 0, 11, -4, 13, 14, 26, F)
    a.box("body", 0, 10, 7, 15, 17, 15, W)
    a.box("body", 0, 25, 6, 11, 5, 13, W, turn=(-6, 0, 0))
    a.box("body", 0, 23.6, -4, 9, 3, 12, F, turn=(10, 0, 0))
    a.box("body", 0, 7, 9, 9, 5, 8, W)
    a.part("head", "body", (0, 20, 13))
    a.box("head", 0, 11, 17, 11, 12, 9, W)
    a.box("head", 0, 21, 16, 12, 5, 8, coat(M, 2.6, rough=1.5))
    a.box("head", 0, 9.6, 20.4, 8, 7, 6, coat(M, 2.8), marks={"+z": art(["        ", " nn  nn ", " nn  nn ", "        ", "  mmmm  ", "        ", "        "], {"n": M[0], "m": M[0]})})
    a.box("head", 0, 5, 16, 5, 7, 4, W)
    eyes(a, "head", 5.3, 17, 19)
    for s, m in SIDES:
        a.box("head", m * 7.4, 20.4, 15, 5, 3, 3, flat(HORN, 2.6), turn=(0, 0, m * 14))
        a.box("head", m * 9.3, 21.6, 15, 2, 5, 2, flat(HORN, 4.6), turn=(0, 0, m * 10))
        a.box("head", m * 6.6, 17.6, 13.2, 3, 2, 2, W, turn=(0, 0, m * -20))
    a.legs(4, 8, -13, 13, 6, 5, 5, coat(M, 3), coat(M, 2.4), HOOF, thigh=(1, 3))
    a.part("tail", "body", (0, 22, -17))
    a.box("tail", 0, 13, -17.6, 1, 10, 1, coat(C, 3))
    a.box("tail", 0, 10, -17.6, 2, 4, 2, W)
    return a


def reindeer():
    C, N = between((66, 54, 46), (160, 140, 120)), between((130, 122, 112), (236, 230, 218))
    F, P = coat(C, 3.8), coat(N, 4.2, rough=1.3)
    a = Beast()
    a.part("body", "", (0, 17, 0))
    a.box("body", 0, 16, 0, 12, 13, 28, coat(C, 3.8, belly=N, under=18.5))
    a.box("body", 0, 17, -13.6, 8, 9, 2, P)
    a.part("neck", "body", (0, 24, 12))
    a.box("neck", 0, 21, 15, 8, 13, 9, P, turn=(38, 0, 0))
    a.box("neck", 0, 17.4, 16.6, 5, 8, 5, P, turn=(16, 0, 0))
    a.part("head", "neck", (0, 32, 17))
    a.box("head", 0, 29.4, 20.6, 7, 7, 9, F)
    a.box("head", 0, 28.8, 26.2, 6, 6, 6, coat(C, 2.8), marks={"+z": lambda u, v, w, h: N[5] if v in (3, 4) else C[0] if v in (1, 2) and u in (1, 4) else None})
    eyes(a, "head", 3.4, 33, 23.4)
    ears(a, "head", 4.6, 33.4, 17.4, 5, 3, 2, P, out=-16)
    H = flat(between((84, 64, 48), (190, 166, 134)), 4)
    for s, m in SIDES:
        a.box("head", m * 2.8, 35.6, 17.6, 2, 9, 2, H, turn=(-34, 0, m * -24))
        a.box("head", m * 6.4, 42, 12.6, 2, 10, 2, H, turn=(-10, 0, m * -26))
        a.box("head", m * 8.4, 50.4, 13.6, 2, 7, 2, H, turn=(30, 0, m * 4))
        a.box("head", m * 8.6, 50, 9.6, 2, 5, 2, H, turn=(-24, 0, m * -10))
        a.box("head", m * 5.4, 45.6, 16.2, 1, 7, 2, H, turn=(28, 0, m * -14))
        a.box("head", m * 2.4, 36.6, 22.4, 1, 3, 7, H, turn=(-18, m * 6, 0))
    a.legs(3.8, 10, -10, 17, 8.5, 4, 5, F, coat(C, 2.4), HOOF, thigh=(1, 2))
    a.part("tail", "body", (0, 27, -14))
    a.box("tail", 0, 23, -14.8, 4, 5, 2, coat(N, 5))
    return a


def fox():
    C, D = between((118, 50, 18), (240, 146, 74)), BLACK
    F, W, B = coat(C, 4), coat(WHITE, 4.6), coat(D, 2.4)
    a = Beast()
    a.part("body", "", (0, 9, 0))
    a.box("body", 0, 8, 0, 8, 8, 20, coat(C, 4, belly=WHITE, under=9.4))
    a.box("body", 0, 8.6, 9, 7, 6, 3, W)
    a.part("head", "body", (0, 15, 9))
    a.box("head", 0, 12.4, 12.4, 9, 7, 7, F, marks={"+z": lambda u, v, w, h: WHITE[5] if v >= 4 and (u < 2 or u > 6) else None})
    a.box("head", 0, 12.4, 17.4, 4, 3, 5, F, marks={"+x": lambda u, v, w, h: WHITE[5] if v > 0 else None, "-x": lambda u, v, w, h: WHITE[5] if v > 0 else None, "+z": lambda u, v, w, h: EYE if v < 2 and 0 < u < 3 else WHITE[4]})
    a.box("head", 0, 14.8, 19.2, 2, 1, 2, B)
    for m in (1, -1):
        a.box("head", m * 2.6, 15.6, 15.6, 2, 2, 1, flat(BLACK, 1), marks={"+z": put(SHINE, (1 if m > 0 else 0, 0))})
    for s, m in SIDES:
        a.box("head", m * 3, 18.6, 11.4, 3, 5, 2, F, turn=(0, 0, m * -8), marks={"+z": lambda u, v, w, h: BLACK[2] if v < 2 else WHITE[3] if u == 1 else None, "-z": lambda u, v, w, h: BLACK[2] if v < 3 else None})
    a.legs(2.5, 7, -7, 9, 4.5, 3, 3, F, B, thigh=(1, 2))
    a.part("tail", "body", (0, 14, -10))
    a.box("tail", 0, 9.6, -14.6, 5, 5, 11, F, turn=(-22, 0, 0))
    a.box("tail", 0, 6.4, -20.4, 4, 4, 4, W, turn=(-22, 0, 0))
    return a


def gazelle():
    C = between((130, 84, 44), (234, 182, 124))
    band = lambda f: lambda face, u, v, w, h, at, seed: (WHITE[5] if at[1] < 21 else BLACK[3] if at[1] < 24 else f(face, u, v, w, h, at, seed)) if face[1] != "y" else (WHITE[4] if face == "-y" else f(face, u, v, w, h, at, seed))
    F = coat(C, 4.2, rough=.8)
    a = Beast()
    a.part("body", "", (0, 19, 0))
    a.box("body", 0, 18, 0, 9, 11, 22, band(F))
    a.box("body", 0, 19, -10.8, 7, 9, 2, coat(WHITE, 5))
    a.part("neck", "body", (0, 26, 9))
    a.box("neck", 0, 25, 11.4, 5, 13, 6, F, turn=(26, 0, 0))
    a.part("head", "neck", (0, 35, 12))
    a.box("head", 0, 34, 15.4, 6, 6, 7, F)
    a.box("head", 0, 33.6, 20, 4, 4, 5, coat(C, 5), marks={"+z": art([" nn ", " nn ", " ww ", "wwww"], {"n": EYE, "w": WHITE[4]}), "+x": lambda u, v, w, h: BLACK[4] if v == 1 else None, "-x": lambda u, v, w, h: BLACK[4] if v == 1 else None})
    eyes(a, "head", 2.9, 37, 17)
    ears(a, "head", 4.4, 37.4, 13, 5, 3, 1, coat(C, 5), out=-32)
    for s, m in SIDES:
        a.box("head", m * 1.8, 39.4, 14, 2, 7, 2, flat(HORN, 1.4), turn=(-20, 0, m * -8))
        a.box("head", m * 3, 45.4, 11.8, 1, 6, 1, flat(HORN, 2), turn=(4, 0, m * -4))
    a.legs(3, 8, -8, 19, 9.5, 3, 4, F, coat(C, 5), HOOF, thigh=(1, 2))
    a.part("tail", "body", (0, 27, -11))
    a.box("tail", 0, 21.6, -12.4, 2, 6, 1, flat(BLACK, 2))
    return a


def zebra():
    def striped(ways="z", width=2.6, dark=.5):
        """Stripes across `ways`, bent by the noise."""
        def f(face, u, v, w, h, at, seed):
            x, y, z = at
            t = {"z": z + .22 * y, "y": y}[ways] + 2.6 * (noise(y / 5 + 3, z / 6 + 9) - .5)
            on = math.sin(t * math.pi / width) > dark - .5 + .12
            n = chance(seed, face, u, v)
            return pick(BLACK, 1.4 + n) if on and face != "-y" else pick(WHITE, 4 + n * 1.6 + (.6 if face == "+y" else 0))
        return f
    a = Beast()
    a.part("body", "", (0, 18, 0))
    a.box("body", 0, 17, 0, 12, 13, 28, striped())
    a.part("neck", "body", (0, 26, 11))
    a.box("neck", 0, 23, 14.6, 7, 16, 9, striped("y", 2.4), turn=(34, 0, 0))
    a.box("neck", 0, 26, 12.4, 2, 17, 4, lambda f, u, v, w, h, at, seed: BLACK[1] if int(at[1] / 2.4) % 2 or v < 1 else WHITE[4], turn=(34, 0, 0))
    a.part("head", "neck", (0, 37, 18))
    a.box("head", 0, 34, 21, 7, 8, 9, striped("z", 1.9))
    a.box("head", 0, 33, 27, 6, 6, 6, flat(BLACK, 2.6), marks={"+z": put(EYE, (1, 1), (4, 1)), "+y": lambda u, v, w, h: WHITE[4] if v < 2 and u % 2 else None})
    eyes(a, "head", 3.4, 38.4, 23.4)
    ears(a, "head", 2.8, 41.4, 18.4, 3, 5, 2, striped("y", 2), out=10)
    a.box("head", 0, 41.4, 19.4, 2, 3, 4, flat(BLACK, 1.6))
    L = striped("y", 1.6)
    a.legs(3.8, 10, -10, 18, 9, 4, 5, L, L, HOOF, thigh=(1, 2))
    a.part("tail", "body", (0, 28, -14))
    a.box("tail", 0, 20, -14.8, 2, 9, 1, striped("y", 1.4))
    a.box("tail", 0, 15, -14.8, 2, 6, 2, flat(BLACK, 2))
    return a


def camel():
    C = between((116, 78, 42), (226, 176, 116))
    F, T = coat(C, 4.2), coat(C, 2.8, rough=1.5, clump=(3, 1.8))
    a = Beast()
    a.part("body", "", (0, 22, 0))
    a.box("body", 0, 21, 0, 13, 13, 30, F)
    a.box("body", 0, 32, -1, 11, 5, 16, T)
    a.box("body", 0, 36, -1, 8, 4, 10, T)
    a.box("body", 0, 39.6, -1, 5, 2, 5, T)
    a.part("neck", "body", (0, 26, 13))
    a.box("neck", 0, 21.6, 18.6, 7, 9, 11, F, turn=(-10, 0, 0))
    a.box("neck", 0, 26, 23, 6, 16, 7, F, turn=(8, 0, 0))
    a.box("neck", 0, 20.4, 20.6, 4, 4, 8, T, turn=(-14, 0, 0))
    a.part("head", "neck", (0, 41, 24))
    a.box("head", 0, 39.6, 26, 7, 7, 9, F)
    a.box("head", 0, 38.6, 32, 6, 6, 7, coat(C, 4.8), marks={"+z": art(["      ", " n  n ", "      ", " mmmm ", "      ", "      "], {"n": C[0], "m": C[1]})})
    a.box("head", 0, 46, 24.4, 6, 2, 5, T)
    eyes(a, "head", 3.4, 43, 28.6)
    ears(a, "head", 3.4, 45.4, 22.6, 2, 3, 2, T, out=20)
    a.legs(4, 11, -11, 22, 11, 5, 5, F, coat(C, 3.6), thigh=(1, 3))
    for e, z in (("f", 11), ("b", -11)):
        for s, m in SIDES:
            a.box(f"shin_{e}{s}", m * 4, 0, z + .6, 6, 2, 7, T)
            a.box(f"shin_{e}{s}", m * 4, 9.6, z + .4, 5, 3, 5, T)
    a.part("tail", "body", (0, 31, -15))
    a.box("tail", 0, 21, -15.8, 2, 11, 1, F)
    a.box("tail", 0, 18, -15.8, 3, 4, 2, T)
    return a


def tortoise():
    S, K = between((62, 44, 20), (206, 164, 84)), between((70, 66, 44), (166, 156, 112))

    def shell(face, u, v, w, h, at, seed):
        x, y, z = at
        p, q = (x, z) if face[1] == "y" else (z, y * 1.3) if face[1] == "x" else (x, y * 1.3)
        # plates of 6 px with dark seams, lighter to their middles
        q += 3 * (math.floor(p / 6) % 2)
        dp, dq = abs(p / 6 % 1 - .5), abs(q / 6 % 1 - .5)
        e = max(dp, dq)
        return pick(S, .4 if e > .42 else 6.2 - 8 * e + (chance(seed, face, u, v) - .5))
    L = flat(K, 3.2)
    a = Beast()
    a.part("body", "", (0, 6, 0))
    a.box("body", 0, 5, 0, 18, 4, 24, shell)
    a.box("body", 0, 8, 0, 16, 5, 21, shell)
    a.box("body", 0, 12.6, 0, 11, 3, 15, shell)
    a.box("body", 0, 4, 0, 15, 2, 20, flat(S, 5))
    a.part("head", "body", (0, 7, 11))
    a.box("head", 0, 5.6, 13, 4, 4, 5, L)
    a.box("head", 0, 6, 17, 6, 5, 6, flat(K, 3.8), marks={"+z": lambda u, v, w, h: K[0] if v == 3 and 0 < u < 5 else None})
    eyes(a, "head", 2.8, 8.4, 18)
    for e, z in (("f", 9), ("b", -9)):
        for s, m in SIDES:
            a.part(f"leg_{e}{s}", "body", (m * 7, 6, z))
            a.box(f"leg_{e}{s}", m * 7.4, 0, z, 5, 7, 5, L)
            a.box(f"leg_{e}{s}", m * 7.4, 0, z + 2.2, 4, 1, 2, flat(HORN, 5))
    a.part("tail", "body", (0, 6, -11))
    a.box("tail", 0, 4.4, -13, 2, 2, 4, L, turn=(-20, 0, 0))
    return a


def penguin():
    B, W = coat(between((18, 22, 32), (78, 88, 108)), 2.6, rough=.6), coat(WHITE, 5.4, rough=.5)
    front = lambda u, v, w, h: pick(WHITE, 5 + (chance(u, v) > .7)) if 1 <= u < w - 1 else None
    a = Beast()
    a.part("body", "", (0, 4, 0))
    a.box("body", 0, 3, 0, 14, 14, 12, B, marks={"+z": front})
    a.box("body", 0, 16, -.2, 12, 8, 10, B, marks={"+z": lambda u, v, w, h: near((246, 206, 110)) if v < 2 and 1 < u < w - 2 else front(u, v, w, h)})
    a.box("body", 0, 4, .8, 11, 12, 12, W)
    a.box("body", 0, 2, -6.4, 6, 4, 4, B, turn=(24, 0, 0))
    a.part("head", "body", (0, 24, 0))
    a.box("head", 0, 23, .4, 8, 8, 8, coat(BLACK, 1.6, rough=.6))
    for s, m in SIDES:
        a.box("head", m * 3.8, 24, -.4, 1, 4, 4, flat(ORANGE, 5.6))
    a.box("head", 0, 26, 6, 2, 2, 6, flat(BLACK, 2), marks={"+x": lambda u, v, w, h: ORANGE[5] if v == 1 else None, "-x": lambda u, v, w, h: ORANGE[5] if v == 1 else None})
    eyes(a, "head", 3.8, 28, 2)
    for s, m in SIDES:
        a.part("arm_" + s, "body", (m * 6.6, 22, 0))
        a.box("arm_" + s, m * 7.6, 7, 0, 2, 16, 6, B, turn=(0, 0, m * 5), marks={("-x" if m > 0 else "+x"): lambda u, v, w, h: WHITE[4] if v > 1 and 0 < u < w - 1 else None})
    for s, m in SIDES:
        a.part("leg_" + s, "body", (m * 3.4, 4, 0))
        a.box("leg_" + s, m * 3.4, 1, 0, 4, 4, 5, B)
        a.box("leg_" + s, m * 3.4, 0, 2, 5, 2, 8, flat(BLACK, 3.6))
    return a


def frog():
    G, Y = between((32, 68, 16), (142, 190, 62)), between((150, 148, 80), (238, 232, 168))

    def spotted(face, u, v, w, h, at, seed):
        x, y, z = at
        if y < 3.4 and face != "+y":
            return pick(Y, 4 + chance(seed, u, v))
        n = noise(x / 2.4 + 20, z / 2.4 + 30)
        return pick(G, .8 if n > .68 else 4.4 + 2 * (n - .5) + (chance(seed, face, u, v) - .5) + (.7 if face == "+y" else 0))
    a = Beast()
    a.part("body", "", (0, 3, 0))
    a.box("body", 0, 2, -1.6, 11, 6, 11, spotted, turn=(-14, 0, 0))
    a.box("body", 0, 3, 4.6, 11, 6, 7, spotted, marks={"+z": lambda u, v, w, h: G[0] if v == 3 else Y[5] if v > 3 else None})
    for m in (1, -1):
        a.box("body", m * 3.6, 8, 4.4, 3, 3, 4, spotted, marks={("+x" if m > 0 else "-x"): lambda u, v, w, h: EYE if v == 1 and 0 < u < 3 else YELLOW[5] if v < 2 else None, "+z": lambda u, v, w, h: EYE if v == 1 and u == 1 else YELLOW[5] if v < 2 else None})
    for s, m in SIDES:
        a.part("leg_f" + s, "body", (m * 4.6, 4, 4))
        a.box("leg_f" + s, m * 5.2, 0, 4, 2, 5, 2, spotted)
        a.box("leg_f" + s, m * 5.6, 0, 5, 4, 1, 4, flat(G, 4))
    for s, m in SIDES:
        a.part("leg_b" + s, "body", (m * 5, 4, -4))
        a.box("leg_b" + s, m * 6.4, 1.6, -3.6, 4, 4, 8, spotted, turn=(20, m * 14, 0))
        a.box("leg_b" + s, m * 7.4, 0, -3.4, 3, 2, 8, spotted, turn=(0, m * 20, 0))
        a.box("leg_b" + s, m * 8, 0, 1, 4, 1, 5, flat(G, 4.4), turn=(0, m * 20, 0))
    # drawn front left, front right, back left, back right by its row
    return a


def crab():
    R, P = between((106, 28, 14), (242, 124, 72)), between((180, 130, 90), (250, 222, 184))
    S = lambda face, u, v, w, h, at, seed: pick(P, 4 + chance(seed, u, v)) if face == "-y" else pick(R, 4 + 2.6 * (noise(at[0] / 2 + 9, at[2] / 2 + 50) - .5) + {"+y": 1}.get(face, -.6) + .6 * (chance(seed, face, u, v) - .5))
    a = Beast()
    a.part("body", "", (0, 5, 0))
    a.box("body", 0, 4, 0, 11, 4, 17, S)
    a.box("body", .4, 7, 0, 9, 2, 13, S)
    for s in (1, -1):
        # the eyes on stalks and the claws, held out ahead of its face
        a.box("body", 4.6, 7, s * 2.6, 1, 4, 1, flat(R, 3))
        a.box("body", 4.8, 10.4, s * 2.6, 2, 2, 2, flat(BLACK, 1), marks={"+x": put(SHINE, (0, 0))})
        a.box("body", 6.6, 4, s * 8.4, 6, 3, 3, S, turn=(0, s * -24, 0))
        a.box("body", 11, 3.4, s * 8, 6, 5, 4, S, turn=(0, s * 22, 0))
        a.box("body", 15, 6, s * 6.4, 5, 2, 2, flat(R, 5.4), turn=(0, s * 30, 10))
        a.box("body", 14.8, 3.6, s * 6.8, 4, 2, 3, flat(P, 4), turn=(0, s * 26, 0))
    for name, z, x in (("leg_fl", 1, 3), ("leg_fr", -1, 3), ("leg_ml", 1, 0), ("leg_mr", -1, 0), ("leg_bl", 1, -3), ("leg_br", -1, -3)):
        a.part(name, "body", (x, 6, z * 8))
        a.box(name, x, 5.2, z * 10.6, 2, 2, 7, S, turn=(z * -20, 0, 0))
        a.box(name, x, .4, z * 14.6, 1, 7, 2, flat(R, 3), turn=(z * -20, 0, 0))
    return a


def gull():
    G = between((96, 104, 114), (190, 198, 206))
    W = coat(WHITE, 5.4, rough=.5)

    def wing(face, u, v, w, h, at, seed):
        return pick(BLACK, 2 + chance(seed, u, v)) if at[2] < -8.5 else WHITE[6] if at[1] < 6 and face[1] == "x" else pick(G, 4.4 + 1.4 * (chance(seed, face, u // 2, v) - .5))
    a = Beast()
    a.part("body", "", (0, 5, 0))
    a.box("body", 0, 5, 0, 7, 7, 13, W)
    a.box("body", 0, 7, -8, 5, 3, 6, W, turn=(-6, 0, 0))
    a.part("head", "body", (0, 11, 5))
    a.box("head", 0, 9.6, 5.6, 5, 5, 4, W, turn=(16, 0, 0))
    a.box("head", 0, 12.6, 7, 5, 5, 6, W)
    a.box("head", 0, 13, 11.4, 2, 2, 5, flat(YELLOW, 5), marks={"+x": put(near((200, 40, 24)), (1, 1), (0, 1)), "-x": put(near((200, 40, 24)), (3, 1), (4, 1))})
    eyes(a, "head", 2.4, 15, 8.2)
    a.bird(6, 2, 0, ORANGE, (2, 5, 17), (3.6, 12, 5, wing))
    return a


def duck():
    H, B, G = between((8, 56, 34), (60, 160, 96)), between((62, 36, 22), (150, 98, 64)), between((112, 104, 96), (206, 200, 190))

    def wing(face, u, v, w, h, at, seed):
        x, y, z = at
        if face[1] == "x" and -7 < z < -3 and y < 7.5:
            return near((44, 78, 178)) if y > 5.2 else WHITE[6]
        return pick(B if z < -7 else G, 3 + 1.8 * (chance(seed, face, u // 2, v) - .5))
    a = Beast()
    a.part("body", "", (0, 3, 0))
    a.box("body", 0, 3, 0, 9, 7, 16, lambda f, u, v, w, h, at, seed: pick(B if at[2] > 3 else G, 4 + 1.6 * (chance(seed, f, u, v) - .5) + (.6 if f == "+y" else 0)))
    a.box("body", 0, 6.6, -9, 6, 3, 5, flat(BLACK, 2), turn=(16, 0, 0))
    a.box("body", 0, 6, -10.4, 5, 2, 5, flat(WHITE, 5), turn=(14, 0, 0))
    a.part("head", "body", (0, 9, 6))
    a.box("head", 0, 8.4, 7, 4, 5, 4, lambda f, u, v, w, h, at, seed: WHITE[6] if 9.8 < at[1] < 11 else pick(H, 3.4 + chance(seed, f, u, v)))
    a.box("head", 0, 12, 7.8, 6, 5, 7, coat(H, 4, rough=.8))
    a.box("head", 0, 12.4, 13, 4, 2, 5, flat(YELLOW, 4.4))
    eyes(a, "head", 2.9, 14, 9)
    a.bird(4, 2.2, -.6, ORANGE, (2, 5, 13), (4.6, 9.6, 4.4, wing), foot=(4, 4))
    return a


def robin():
    B, R, G = between((62, 48, 30), (150, 124, 84)), between((156, 62, 14), (246, 140, 58)), between((130, 126, 116), (226, 222, 210))
    F = coat(B, 4, rough=.6)
    breast = lambda f, u, v, w, h, at, seed: pick(R if at[1] > 7.5 and (f == "+z" or at[2] > 1.5) and f != "+y" else G if f in ("+z", "-y") or at[1] < 6 else B, 4 + 1.2 * (chance(seed, f, u, v) - .5))
    a = Beast()
    a.part("body", "", (0, 4, 0))
    a.box("body", 0, 4, 0, 7, 7, 9, breast, turn=(-14, 0, 0))
    a.box("body", 0, 6, -6.4, 3, 2, 6, F, turn=(16, 0, 0))
    a.part("head", "body", (0, 10, 2))
    a.box("head", 0, 9.6, 2.6, 7, 6, 6, lambda f, u, v, w, h, at, seed: pick(R if f != "+y" and (f == "+z" and v > 0 or at[2] > 2.6 and at[1] < 14) else B, 4 + 1.2 * (chance(seed, f, u, v) - .5)))
    a.box("head", 0, 11.6, 6.4, 1, 1, 3, flat(BLACK, 3))
    eyes(a, "head", 3.4, 12.4, 4.2)
    a.bird(5, 1.8, 0, between((70, 44, 30), (150, 104, 78)), (1, 5, 9), (3.8, 10.4, 3, coat(B, 3, rough=.8)), foot=(2, 3))
    return a


def parrot():
    R, B = between((128, 10, 16), (240, 66, 50)), between((14, 44, 130), (66, 140, 226))
    F = coat(R, 4, rough=.6)

    def wing(face, u, v, w, h, at, seed):
        z = at[2] + 2 * (chance(seed, v) - .5)
        return pick(R if z > 0 else YELLOW if z > -3.4 else B, 4 + 1.4 * (chance(seed, face, u, v) - .5))
    a = Beast()
    a.part("body", "", (0, 4, 0))
    a.box("body", 0, 4, 0, 8, 12, 8, F, turn=(18, 0, 0))
    a.box("body", 0, 0.6, -8, 4, 2, 14, lambda f, u, v, w, h, at, seed: pick(B if at[2] < -9 or (u == 0 or u == w - 1) else R, 4 + chance(seed, f, u, v)), turn=(-24, 0, 0))
    a.part("head", "body", (0, 15, 2))
    a.box("head", 0, 14, 3, 7, 7, 8, F)
    for m in (1, -1):
        a.box("head", m * 3.3, 15, 4.6, 1, 4, 4, flat(WHITE, 5), marks={("+x" if m > 0 else "-x"): lambda u, v, w, h: EYE if 1 <= u < 3 and 0 < v < 3 else None})
    a.box("head", 0, 16, 7.8, 3, 4, 4, flat(WHITE, 4.6))
    a.box("head", 0, 13.4, 8.4, 3, 3, 2, flat(BLACK, 2))
    a.bird(5, 2, 1, HOOF, (2, 7, 15), (4, 15, 4, wing), foot=(3, 4))
    return a


def heron():
    G, D = between((78, 90, 106), (176, 188, 202)), between((22, 28, 42), (74, 84, 106))
    F, W = coat(G, 4.4, rough=.6), coat(WHITE, 5, rough=.6)
    wing = lambda f, u, v, w, h, at, seed: pick(D if at[2] < -7 or at[1] < 17 else G, 3.6 + 1.6 * (chance(seed, f, u // 2, v) - .5))
    a = Beast()
    a.part("body", "", (0, 15, 0))
    a.box("body", 0, 15, 0, 8, 8, 16, F, turn=(-8, 0, 0))
    a.box("body", 0, 15, -10, 5, 3, 6, F, turn=(14, 0, 0))
    a.box("body", 0, 14.4, 7, 5, 6, 3, W, turn=(20, 0, 0))
    a.part("neck", "body", (0, 21, 6))
    a.box("neck", 0, 19, 9, 4, 8, 4, W, turn=(24, 0, 0))
    a.box("neck", 0, 25, 9, 3, 11, 3, lambda f, u, v, w, h, at, seed: BLACK[2] if f == "+z" and u == 1 and v % 3 else pick(WHITE, 4.6 + chance(seed, f, u, v)), turn=(-14, 0, 0))
    a.part("head", "neck", (0, 35, 8))
    a.box("head", 0, 34, 9, 4, 5, 7, W)
    a.box("head", 0, 38, 6, 3, 2, 8, flat(D, 1.4), turn=(-8, 0, 0))
    a.box("head", 0, 35, 17, 2, 2, 10, flat(YELLOW, 4.6))
    eyes(a, "head", 1.9, 36.4, 11)
    a.bird(16, 2, -1, between((86, 70, 40), (170, 146, 92)), (2, 8, 20), (4, 23, 6, wing), foot=(4, 5))
    for s, m in SIDES:
        a.box("leg_" + s, m * 2, 11, -1, 2, 5, 2, F)
        a.box("leg_" + s, m * 2, 6.6, -1, 2, 2, 2, flat(HORN, 3))
    return a


def reef_fish():
    B = between((16, 52, 150), (74, 160, 240))

    def side(face, u, v, w, h, at, seed):
        x, y, z = at
        c = BLACK if abs(z - 5.5 - .3 * (y - 8)) < 1 or abs(z + 3 + .2 * (y - 8)) < 1.1 else YELLOW if z < -3 or y < 5 else B
        return pick(c, 4.6 + 1.2 * (chance(seed, face, u, v) - .5) + (y - 8) * .1)
    a = Beast()
    a.part("head", "", (0, 8, 3))
    a.box("head", 0, 4.6, 6, 4, 7, 6, side)
    a.box("head", 0, 5.6, 9, 3, 3, 3, flat(YELLOW, 5))
    eyes(a, "head", 1.9, 8.4, 6.8)
    a.part("body", "head", (0, 8, 3))
    a.box("body", 0, 2.6, -1, 4, 11, 9, side)
    a.box("body", 0, 13, -1.6, 1, 3, 9, flat(YELLOW, 5), turn=(8, 0, 0))
    a.box("body", 0, 1, -2, 1, 3, 6, flat(YELLOW, 4), turn=(-10, 0, 0))
    for m in (1, -1):
        a.box("body", m * 2.6, 6, 1.4, 1, 3, 4, flat(YELLOW, 5), turn=(0, m * -30, 0))
    a.part("tail", "body", (0, 8, -5))
    a.box("tail", 0, 6, -7, 2, 4, 5, side)
    a.box("tail", 0, 3, -10.4, 1, 10, 4, flat(YELLOW, 5.4))
    return a


def boar():
    C, M, P = between((44, 32, 26), (146, 116, 88)), between((22, 17, 16), (92, 72, 58)), between((96, 58, 54), (206, 150, 134))
    F, B = coat(C, 3.6, rough=1.4, clump=(1.8, 4.2), belly=M, under=7.6), coat(M, 2.6, rough=1.6, clump=(3.4, 1.6))
    a = Beast()
    a.part("body", "", (0, 9, 0))
    a.box("body", 0, 6.4, -5, 11, 11, 16, F)
    a.box("body", 0, 6, 5.4, 13, 14, 12, F)
    a.box("body", 0, 18.6, 4.4, 5, 4, 12, B, turn=(8, 0, 0))
    a.box("body", 0, 16.4, -5.4, 3, 3, 13, B, turn=(-7, 0, 0))
    a.part("head", "body", (0, 13, 11))
    a.box("head", 0, 8, 14, 10, 11, 8, F, turn=(8, 0, 0))
    a.box("head", 0, 7, 19.4, 7, 8, 6, coat(C, 3.2, rough=1.2), turn=(10, 0, 0))
    a.box("head", 0, 6.4, 23.6, 5, 5, 5, coat(C, 2.6), turn=(6, 0, 0))
    a.box("head", 0, 6.4, 26.2, 6, 5, 2, flat(P, 3.6), marks={"+z": art(["      ", " n  n ", " n  n ", "      ", "      "], {"n": P[0]})})
    eyes(a, "head", 4.8, 13.6, 17.4)
    for s, m in SIDES:
        a.box("head", m * 3.4, 5.6, 22.6, 2, 2, 2, flat(HORN, 5))
        a.box("head", m * 4.2, 6.6, 23, 1, 4, 1, flat(WHITE, 4), turn=(12, 0, m * -14))
    ears(a, "head", 4, 17.4, 11.6, 4, 5, 2, coat(M, 3.4), out=20, back=14)
    a.legs(3.6, 6.4, -9, 9, 4.5, 4, 4, coat(M, 3.4), coat(M, 2.2), HOOF, thigh=(1, 2))
    a.part("tail", "body", (0, 15, -13))
    a.box("tail", 0, 9.6, -13.8, 1, 6, 1, F, turn=(10, 0, 0))
    a.box("tail", 0, 7.6, -14.4, 2, 3, 2, B)
    return a


def deer():
    C, N = between((74, 38, 20), (204, 128, 72)), between((140, 116, 92), (240, 226, 202))
    F, W = coat(C, 4), coat(N, 4.4)
    a = Beast()
    a.part("body", "", (0, 20, 0))
    a.box("body", 0, 18.6, 7, 10, 13, 12, coat(C, 4, belly=N, under=20.4))
    a.box("body", 0, 19.6, -5, 9, 11, 16, coat(C, 4, belly=N, under=21))
    a.box("body", 0, 21, -13, 7, 9, 2, lambda face, u, v, w, h, at, seed: BLACK[2] if face == "-z" and u in (0, w - 1) else W(face, u, v, w, h, at, seed))
    a.part("neck", "body", (0, 28, 11))
    a.box("neck", 0, 24.6, 14, 6, 15, 8, F, turn=(26, 0, 0))
    a.box("neck", 0, 23.6, 16.2, 4, 9, 5, coat(C, 2.6, rough=1.5), turn=(16, 0, 0))
    a.part("head", "neck", (0, 38, 17))
    a.box("head", 0, 36, 19.6, 6, 7, 8, F)
    a.box("head", 0, 35.6, 25, 4, 5, 6, coat(C, 4.6, belly=N, under=37.4), marks={"+z": art([" nn ", " nn ", "wwww", "wwww", "    "], {"n": EYE, "w": N[5]})})
    eyes(a, "head", 2.9, 39.4, 21.4)
    ears(a, "head", 4.8, 40.4, 17, 5, 3, 2, W, out=-24)
    H = lambda k: flat(between((92, 66, 44), (214, 188, 150)), k)
    for s, m in SIDES:
        a.box("head", m * 2.2, 42, 18.4, 2, 7, 2, H(3), turn=(-20, 0, m * -24))
        a.box("head", m * 5.4, 47, 15.6, 2, 9, 2, H(3.6), turn=(-8, 0, m * -30))
        a.box("head", m * 7.8, 54.4, 15.4, 1, 6, 1, H(5.4), turn=(8, 0, m * 12))
        a.box("head", m * 2.7, 43, 21.4, 1, 1, 6, H(5), turn=(-32, 0, 0))
        a.box("head", m * 4.9, 48.8, 18.6, 1, 1, 6, H(5), turn=(-40, 0, 0))
        a.box("head", m * 8.6, 53.4, 12.8, 1, 5, 1, H(5.4), turn=(-28, 0, m * -20))
    a.legs(3.2, 9, -9, 20, 10, 3, 4, F, coat(C, 3), HOOF, thigh=(1, 3))
    a.part("tail", "body", (0, 29, -13))
    a.box("tail", 0, 24.4, -14.2, 3, 5, 1, W, turn=(10, 0, 0))
    return a


def hare():
    C, N = between((74, 56, 42), (196, 162, 124)), between((150, 138, 124), (244, 238, 228))
    F, W = coat(C, 3.8, rough=1.3, clump=(1.6, 2)), coat(N, 4.6)
    a = Beast()
    a.part("body", "", (0, 5, 0))
    a.box("body", 0, 3, 2.4, 6, 7, 8, coat(C, 3.8, rough=1.3, clump=(1.6, 2), belly=N, under=4.6))
    a.box("body", 0, 2.4, -4, 8, 9, 9, coat(C, 3.8, rough=1.3, clump=(1.6, 2), belly=N, under=4))
    a.part("head", "body", (0, 9, 5.4))
    a.box("head", 0, 8.4, 7.6, 5, 6, 6, F)
    a.box("head", 0, 8, 10.8, 4, 4, 3, coat(C, 4.6, belly=N, under=10), marks={"+z": put(near((196, 120, 116)), (1, 1), (2, 1))})
    eyes(a, "head", 2.4, 11, 8.8)
    a.part("ears", "head", (0, 14, 5.8))
    for s, m in SIDES:
        a.box("ears", m * 1.5, 13.4, 5.8, 2, 10, 1, F, turn=(-14, 0, m * -7), marks={"+z": lambda u, v, w, h, m=m: C[0] if v < 2 else near((206, 146, 132)) if u == (0 if m > 0 else 1) else None, "-z": lambda u, v, w, h: C[0] if v < 2 else None})
    for e, x, z, l in (("f", 1.7, 4, 3), ("b", 3, -4, 7)):
        for s, m in SIDES:
            leg = f"leg_{e}{s}"
            a.part(leg, "body", (m * x, 5, z))
            if e == "f":
                a.box(leg, m * x, 0, z, 2, 6, 2, F)
                a.box(leg, m * x, 0, z + .6, 2, 1, l, W)
            else:
                a.box(leg, m * x, 1.4, z - .4, 3, 6, 6, F)
                a.box(leg, m * x, 0, z + .8, 2, 2, l, coat(C, 4.8))
    a.part("tail", "body", (0, 8, -8))
    a.box("tail", 0, 7, -9.4, 4, 4, 3, W, marks={"+y": lambda u, v, w, h: C[0] if 0 < u < 3 else None})
    return a


def wolf():
    C, D, N = between((60, 58, 60), (182, 174, 162)), between((28, 27, 30), (104, 98, 94)), between((136, 128, 118), (236, 230, 220))
    F, S, W = coat(C, 3.8, rough=1.4), coat(D, 3, rough=1.6), coat(N, 4)
    back = lambda top, k=3.8: lambda face, u, v, w, h, at, seed: (S if at[1] + 2.4 * noise(at[2] / 3 + 5, seed) > top else F if at[1] > top - 8 else W)(face, u, v, w, h, at, seed)
    a = Beast()
    a.part("body", "", (0, 19, 0))
    a.box("body", 0, 17, 7.4, 11, 14, 13, back(28))
    a.box("body", 0, 18.4, -5.4, 9, 11, 16, back(27.4))
    a.box("body", 0, 30, 6.4, 7, 2, 10, S, turn=(4, 0, 0))
    a.part("neck", "body", (0, 26, 12))
    a.box("neck", 0, 21, 14.6, 10, 13, 8, back(31), turn=(20, 0, 0))
    a.box("neck", 0, 20, 16.4, 7, 9, 5, W, turn=(12, 0, 0))
    a.part("head", "neck", (0, 32, 16))
    a.box("head", 0, 28.4, 20.4, 9, 8, 8, back(34.4), marks={"+z": lambda u, v, w, h: N[5] if v > 3 and (u < 2 or u > 6) else D[2] if u == 4 and v < 3 else None})
    for m in (1, -1):
        a.box("head", m * 5, 28, 18.4, 2, 6, 4, W, turn=(0, m * 12, m * 8))
        a.box("head", m * 2.6, 32.4, 24.2, 2, 1, 1, lambda f, u, v, w, h, at, seed, m=m: EYE if (at[0] < 2.6 if m > 0 else at[0] > -2.6) else near((232, 176, 58)))
        a.box("head", m * 2.7, 33.4, 24.1, 3, 1, 1, flat(D, 1))
    a.box("head", 0, 29.6, 26.6, 4, 3, 7, F, marks={"+x": lambda u, v, w, h: N[4] if v > 0 else None, "-x": lambda u, v, w, h: N[4] if v > 0 else None, "+z": lambda u, v, w, h: EYE if v < 2 and 0 < u < 3 else N[4]})
    a.box("head", 0, 28, 26, 3, 2, 6, flat(N, 4))
    a.box("head", 0, 31.8, 29.4, 2, 1, 2, flat(BLACK, .6))
    for s, m in SIDES:
        a.box("head", m * 3.1, 35.6, 18.8, 3, 5, 2, S, turn=(0, 0, m * -7), marks={"+z": lambda u, v, w, h: N[3] if u == 1 and v > 1 else None})
    a.legs(3.2, 8.4, -9.4, 19, 9.5, 4, 5, F, W, thigh=(1, 3))
    for e, z in (("f", 8.4), ("b", -9.4)):
        for s, m in SIDES:
            a.box(f"shin_{e}{s}", m * 3.33, 0, z + 1, 4, 2, 5, W, marks={"+z": lambda u, v, w, h: D[0] if v == 1 and u % 2 else None})
    a.part("tail", "body", (0, 27, -13))
    a.box("tail", 0, 18, -15.4, 4, 10, 4, S, turn=(24, 0, 0))
    a.box("tail", 0, 11.4, -18.2, 5, 9, 5, F, turn=(12, 0, 0))
    a.box("tail", 0, 8.8, -18.8, 3, 4, 3, S, turn=(12, 0, 0))
    return a


def snake():
    """Eight lengths, thick in the middle, each turning on the one ahead of it: a wave runs down them as it goes."""
    G, D, Y = between((54, 74, 26), (176, 190, 84)), between((26, 30, 16), (88, 84, 40)), between((140, 132, 70), (232, 226, 164))

    def skin(face, u, v, w, h, at, seed):
        x, y, z = at
        r = chance(seed, face, math.floor(u), math.floor(v))
        if y < 1.2 or face == "-y":
            return pick(Y, 4 + r)
        if z > 14.5:
            return pick(G, 3.4 + r + (face == "+y") * .8)
        t = (z + 40) % 8 - 4  # a dark diamond every quarter metre, pale at its edge
        d = abs(t) / 3.4 + abs(x) / 3.4
        return pick(D, 2 + r * 1.4) if d < .86 else pick(Y, 3.4) if d < 1.15 and face == "+y" else pick(G, 3 + r * 1.2 + (face == "+y") * .6)

    a = Beast()
    a.part("head", "", (0, 2.4, 14))
    a.box("head", 0, 1, 17, 7, 4, 6, skin, marks={"+y": lambda u, v, w, h: D[2] if abs(u - 3) == 3 - v // 2 else None})
    a.box("head", 0, 1, 21.4, 5, 3, 4, skin, marks={"+z": lambda u, v, w, h: D[0] if v == 1 else None})
    eyes(a, "head", 3, 3.2, 18.6)
    for m in (1, -1):
        a.box("head", m * .8, 1.8, 26.4, 1, 0, 2, flat(between((120, 24, 28), (210, 60, 56)), 4), turn=(0, m * 16, 0))
    a.box("head", 0, 1.8, 24.4, 1, 0, 3, flat(between((120, 24, 28), (210, 60, 56)), 3))
    ahead, z = "head", 14
    for name, w, h, d in (("neck", 5, 4, 6), ("shoulder", 6, 5, 6), ("middle", 7, 5, 6), ("belly", 7, 5, 6), ("loin", 6, 5, 6), ("rump", 5, 4, 6), ("tail", 4, 3, 6), ("tip", 2, 2, 6)):
        a.part(name, ahead, (0, 2.4, z))
        a.box(name, 0, .1, z - d / 2 + .4, w, h, d + 2, skin)
        ahead, z = name, z - d
    return a


def fish():
    """A trout: a green back with spots, a pink band down its side, a silver belly."""
    G, R, W = between((34, 52, 34), (132, 150, 92)), between((150, 78, 76), (236, 158, 142)), between((136, 142, 142), (246, 248, 244))
    N = flat(between((118, 58, 26), (226, 142, 74)), 3.6)

    def side(face, u, v, w, h, at, seed):
        x, y, z = at
        r = chance(seed, face, math.floor(u), math.floor(v))
        if y > 8.6 or face == "+y":
            return G[0] if r > .84 else pick(G, 2.6 + r)
        return pick(R, 3.6 + r) if y > 7.2 else G[1] if r > .9 and y > 5.6 else pick(W, 3 + r + (y - 5) * .4)
    a = Beast()
    a.part("head", "", (0, 7, 4))
    a.box("head", 0, 4, 6.4, 4, 7, 5, side, marks={"+x": lambda u, v, w, h: G[1] if u == 4 and 1 < v < 6 else None, "-x": lambda u, v, w, h: G[1] if u == 0 and 1 < v < 6 else None})
    a.box("head", 0, 4.6, 9.8, 3, 5, 3, side, marks={"+z": lambda u, v, w, h: G[0] if v == 3 else None})
    eyes(a, "head", 1.9, 7.6, 7.6)
    a.part("body", "head", (0, 7, 4))
    a.box("body", 0, 3, 0, 5, 9, 9, side)
    a.box("body", 0, 11.6, .4, 1, 3, 5, N, turn=(-14, 0, 0))
    a.box("body", 0, 1.4, -2.6, 1, 2, 3, N, turn=(14, 0, 0))
    for m in (1, -1):
        a.box("body", m * 3, 3.8, 2.6, 1, 2, 4, N, turn=(0, m * -28, 0))
    a.part("tail", "body", (0, 7, -4))
    a.box("tail", 0, 4, -6, 3, 6, 5, side)
    a.box("tail", 0, 5, -9, 2, 4, 3, side)
    a.box("tail", 0, 6.8, -12, 1, 6, 4, N, turn=(24, 0, 0))
    a.box("tail", 0, 1.4, -12, 1, 6, 4, N, turn=(-24, 0, 0))
    a.box("tail", 0, 9.6, -5.4, 1, 2, 2, N)
    return a


KINDS = {"boar": boar, "deer": deer, "hare": hare, "wolf": wolf, "snake": snake, "fish": fish, "goat": goat, "bison": bison, "reindeer": reindeer, "fox": fox, "gazelle": gazelle, "zebra": zebra, "camel": camel, "tortoise": tortoise, "penguin": penguin, "frog": frog, "crab": crab, "gull": gull, "duck": duck, "robin": robin, "parrot": parrot, "heron": heron, "reef fish": reef_fish}

if __name__ == "__main__":
    for name in sys.argv[1:] or KINDS:
        a = KINDS[name]()
        a.save(name)
        print(name, sum(len(p["boxes"]) for p in a.parts.values()), "boxes")
