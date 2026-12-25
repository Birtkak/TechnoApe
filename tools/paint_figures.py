"""Draws the players' apes (data/models/ape <kind> <colour>.toml and .png): four kinds in five coats, true to life, painted
boxes at 32 px a metre, palette colours only.

    python tools/paint_figures.py [kind ...]      # no kind: all four, and the Indigenti (`indigenti`)

An ape is a list of boxes round the middle between its feet, in pixels: x to its left, y up, z ahead. Every box belongs to one of
the ten parts that the ape's row in data/creatures.toml moves. Same names, same pictures: the noise is seeded by the box.
A face's pixel that lies inside another box of its part is left out: nobody can see it.
"""
import math, pathlib, sys, tomllib, zlib
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
P = {c["name"]: tuple(int(c["rgb"][i:i + 2], 16) for i in (1, 3, 5)) for c in tomllib.loads((ROOT / "data/palette.toml").read_text(encoding="utf-8"))["colour"]}
COATS = ("brown", "black", "ginger", "white", "blue")
TOP = '''# A player's look (Claude's, listed in data/drafts.txt), drawn by tools/paint_figures.py:
# the ape's parts for the `ape` row's walk, facing +z. Format: docs/design/studio-tools.md "Models".
# Painted boxes at 32 px a metre (ADR 0116); the voxels stay empty.
'''


def shades(name):
    return [P[f"{name} r{i}"] for i in range(1, 9)]


def near(rgb):
    return min(P.values(), key=lambda c: sum((a - b) ** 2 for a, b in zip(c, rgb)))


def between(dark, light, n=8):
    return [near(tuple(a + (b - a) * i / (n - 1) for a, b in zip(dark, light))) for i in range(n)]


def chance(*what):
    return (zlib.crc32(repr(what).encode()) & 0xffff) / 65535


def noise(x, y):
    i, j = math.floor(x), math.floor(y)
    u, v = x - i, y - j
    u, v = u * u * (3 - 2 * u), v * v * (3 - 2 * v)
    a = chance(i, j) * (1 - u) + chance(i + 1, j) * u
    b = chance(i, j + 1) * (1 - u) + chance(i + 1, j + 1) * u
    return a * (1 - v) + b * v


def pick(ramp, k):
    return ramp[max(0, min(len(ramp) - 1, round(k)))]


def turned(turn):
    """The rows of a box's turn: about x, then y, then z, as the engine turns it (models.rs `Bx::frame`)."""
    (sx, cx), (sy, cy), (sz, cz) = ((math.sin(math.radians(a)), math.cos(math.radians(a))) for a in turn)
    return ((cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx), (sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx), (-sy, cy * sx, cy * cx))


class Box:
    def __init__(self, cx, y, cz, w, h, d, paint, turn, marks, seed):
        self.at, self.size, self.paint, self.turn, self.marks, self.seed = [cx - w / 2, y, cz - d / 2], (w, h, d), paint, turn, marks or {}, seed
        self.rows = turned(turn or (0, 0, 0))

    def place(self, q):
        """A point of the box, from its corner, to the ape's pixels."""
        r = [a - s / 2 for a, s in zip(q, self.size)]
        return [a + s / 2 + sum(m * v for m, v in zip(row, r)) for a, s, row in zip(self.at, self.size, self.rows)]

    def holds(self, p, by):
        """Point `p` lies inside, `by` pixels or more from every face."""
        r = [v - a - s / 2 for v, a, s in zip(p, self.at, self.size)]
        q = [sum(self.rows[j][i] * r[j] for j in range(3)) for i in range(3)]
        return all(abs(v) < s / 2 - by for v, s in zip(q, self.size))

    def net(self, others):
        w, h, d = self.size
        im = Image.new("RGBA", (2 * (w + d), h + d))
        px = im.load()
        faces = {"+x": (d + w, d, d, h), "-x": (0, d, d, h), "+y": (d, 0, w, d), "-y": (d + w, 0, w, d), "+z": (d, d, w, h), "-z": (2 * d + w, d, w, h)}
        for f, (a, b, fw, fh) in faces.items():
            for v in range(fh):
                for u in range(fw):
                    s, t = u + .5, v + .5
                    q = {"+x": (w, h - t, d - s), "-x": (0, h - t, s), "+y": (s, h, t), "-y": (s, 0, d - t), "+z": (s, h - t, d), "-z": (w - s, h - t, 0)}[f]
                    if any(o.holds(self.place(q), .75) for o in others):
                        continue
                    c = self.marks[f](u, v, fw, fh) if f in self.marks else None
                    px[a + u, b + v] = (c or self.paint(f, u, v, fw, fh, [i + j for i, j in zip(self.at, q)], self.seed)) + (255,)
        return im


class Ape:
    top = TOP

    def __init__(self, hip, legs, neck, ahead, shoulder, arms, elbow, knee):
        """Where it turns: heights of the hip, neck, shoulder, elbow and knee, how far out its legs and arms are, how far ahead its head."""
        self.parts, self.seed = {}, 0
        self.part("body", "", (0, hip, 0))
        self.part("head", "body", (0, neck, ahead))
        for s, m in (("l", 1), ("r", -1)):
            self.part("arm_" + s, "body", (m * arms, shoulder, 1))
            self.part("fore_" + s, "arm_" + s, (m * arms, elbow, 1))
        for s, m in (("l", 1), ("r", -1)):
            self.part("leg_" + s, "body", (m * legs, hip, 0))
            self.part("shin_" + s, "leg_" + s, (m * legs, knee, 0))

    def part(self, name, parent, pivot):
        self.parts[name] = {"parent": parent, "pivot": list(pivot), "boxes": []}

    def box(self, part, cx, y, cz, w, h, d, paint, turn=None, marks=None):
        """A box with its middle at cx, cz and its foot at y; `marks`: a face's own painter, None where the coat shows."""
        self.seed += 1
        self.parts[part]["boxes"].append(Box(cx, y, cz, w, h, d, paint, turn, marks, self.seed))

    def tuck(self):
        """The arms half a pixel into the widest of the trunk by the shoulder; the elbow turns near the arm's back edge."""
        top = self.parts["arm_l"]["pivot"][1]
        side = max(b.at[0] + b.size[0] for b in self.parts["body"]["boxes"] if b.at[1] < top < b.at[1] + b.size[1] + 7)
        by = side - .5 - self.parts["arm_l"]["boxes"][0].at[0]
        for s, m in (("l", 1), ("r", -1)):
            for n in ("arm_" + s, "fore_" + s):
                p = self.parts[n]
                for b in p["boxes"]:
                    b.at[0] += m * by
                p["pivot"][0] += m * by
            p["pivot"][2] = p["boxes"][0].at[2] + 2.2

    def part_planes(self):
        """No two boxes of a part with a face in one plane, or their paintings fight for it: the later a hair on."""
        for p in self.parts.values():
            for i, b in enumerate(p["boxes"]):
                for ax in range(3):
                    if b.turn and any(b.turn[k] for k in range(3) if k != ax):
                        continue
                    near = [o for o in p["boxes"][:i] if not (o.turn and any(o.turn[k] for k in range(3) if k != ax))]
                    ends = lambda q, at: (at, at + q.size[ax])
                    for step in range(40):
                        at = b.at[ax] + .06 * ((step + 1) // 2) * (-1) ** step
                        if all(abs(e - f) > .05 for o in near for e, f in zip(ends(o, o.at[ax]), ends(b, at))):
                            b.at[ax] = at
                            break

    def save(self, name):
        self.tuck()
        self.part_planes()
        nets = [(n, i, b.net(p["boxes"][:i] + p["boxes"][i + 1:])) for n, p in self.parts.items() for i, b in enumerate(p["boxes"])]
        wide, x, y, row, uv = 256, 0, 0, 0, {}
        for n, i, im in sorted(nets, key=lambda t: -t[2].height):
            if x + im.width > wide:
                x, y, row = 0, y + row, 0
            uv[n, i] = (x, y)
            x, row = x + im.width, max(row, im.height)
        sheet = Image.new("RGBA", (wide, y + row))
        for n, i, im in nets:
            sheet.paste(im, uv[n, i])
        sheet.save(ROOT / f"data/models/{name}.png")
        num = lambda v: repr(round(float(v), 3))
        out, corner = [self.top + 'colours = ["dirt dark"]\n'], {"": [0, 0, 0]}
        for n, p in self.parts.items():
            # the part's own grid of voxels round its boxes; the ape's middle is the cell's, 16 px in
            lo = [math.floor((min(b.at[a] for b in p["boxes"]) + (0, 16)[a != 1]) / 4) for a in range(3)]
            hi = [math.ceil((max(b.at[a] + b.size[a] for b in p["boxes"]) + (0, 16)[a != 1]) / 4) for a in range(3)]
            corner[n] = lo
            w, h, d = (max(1, b - a) for a, b in zip(lo, hi))
            at = [a - b for a, b in zip(lo, corner[p["parent"]])]
            own = [16 - 4 * lo[0], -4 * lo[1], 16 - 4 * lo[2]]
            pivot = ", ".join(num((v + o) / 4) for v, o in zip(p["pivot"], own))
            empty = "\n\n".join("\n".join(["." * w] * d) for _ in range(h))
            out.append(f'\n[[part]]\nname = "{n}"\nparent = "{p["parent"]}"\nat = {at}\npivot = [{pivot}]\nbox = [{w}, {h}, {d}]\nvoxels = """\n{empty}\n"""\n')
            for i, b in enumerate(p["boxes"]):
                turn = f"turn = [{', '.join(num(v) for v in b.turn)}]\n" if b.turn else ""
                out.append(f"\n[[part.boxes]]\nat = [{', '.join(num(v + o) for v, o in zip(b.at, own))}]\nsize = {list(b.size)}\n{turn}uv = {list(uv[n, i])}\n")
        (ROOT / f"data/models/{name}.toml").write_text("".join(out), encoding="utf-8", newline="\n")


def fur(ramp, base=3.0, rough=1.0, clump=(2.2, 5.0)):
    """Fur: clumps longer than wide, a strand here and there with a light tip, lighter up high and on what faces up."""
    def f(face, u, v, w, h, at, seed):
        x, y, z = at
        a, b = z if face[1] == "x" else x, z if face[1] == "y" else y
        n = noise(a / clump[0] + seed * 7.3, b / clump[1]) - .5
        down = b + 3 * chance(seed, math.floor(a))
        r = chance(seed, face, math.floor(a), math.floor(down / 4))
        strand = .9 * (down % 4 < 1.1) if r > .72 else -.8 * (down % 4 < 2.1) if r < .2 else 0
        k = base + .35 + 1.6 * (y / 40 - .45) + rough * (n * 1.8 + strand)
        k += {"+y": .9, "-y": -1.6}.get(face, 0)
        if face[1] != "y":
            k -= .55 * (w > 4 and min(u, w - 1 - u) == 0) + .5 * (v == h - 1)
        return pick(ramp, k)
    return f


def skin(ramp, base=4.0):
    def f(face, u, v, w, h, at, seed):
        k = base + {"+y": .6, "-y": -1}.get(face, -.7 * (v >= h - 1 and h > 3)) + (chance(seed, face, u, v) - .5) * .7
        return pick(ramp, k)
    return f


def art(rows, key):
    """A face drawn in letters."""
    return lambda u, v, w, h: key.get(rows[v][u]) if v < len(rows) and u < len(rows[v]) else None


SIDES = (("l", 1), ("r", -1))


def hand(a, s, m, x, y, w, d, ramp, z=1):
    """A palm, fingers curled a little and a thumb on the inside."""
    f, n = "fore_" + s, 3 if d < 8 else 4
    a.box(f, x, y, z, w, 4, d, skin(ramp, 3.2))
    for i in range(n):
        a.box(f, x - m * .4, y - 3 + .2 * (i % 2), z - d / 2 + d / n * (i + .5), w - 1, 4, max(1, round(d / n - .1)), skin(ramp, 3.6 if i % 2 else 2.7), turn=(0, 0, m * -8))
    a.box(f, x - m * (w / 2 + .3), y - .5, z + d / 2 - 1.2, 2, 4, 2, skin(ramp, 3.4), turn=(-18, 0, m * -14))


def foot(a, s, m, x, w, l, ramp):
    """A foot like a hand: three toes ahead, the big one out to the inside."""
    f = "shin_" + s
    a.box(f, x, 0, 1.5, w, 3, l, skin(ramp, 2.8))
    for i in range(3):
        a.box(f, x + m * (w / 2 - 1 - i * (w - 1) / 3), 0, 2.1 + l / 2 - .4 * (i == 0), 1 if w < 6 else 2, 2, 2, skin(ramp, 3.6))
    a.box(f, x - m * (w / 2 - .2), 0, l / 2 - .9, 2, 2, 4, skin(ramp, 3.4), turn=(0, m * -24, 0))


EYE = {"e": P["eye r1"], "o": near((150, 92, 40))}


def tones(S):
    return EYE | {"n": S[0], "k": S[1], "m": S[1], "d": S[2], "s": S[4], "S": S[5], "h": S[6]}


def chimp(coat):
    C, S = shades(f"ape fur {coat}"), shades("chimp skin")
    F, D, K = fur(C), fur(C, 2.2), tones(S)
    a = Ape(13, 3.4, 29, 2.5, 27, 7.4, 18, 7.5)
    a.box("body", 0, 13, 0, 12, 14, 8, F)
    a.box("body", 0, 21, 1, 14, 7, 9, F, turn=(9, 0, 0))
    a.box("body", 0, 14, 1.4, 10, 8, 8, fur(C, 3.6))
    a.box("body", 0, 26, .3, 10, 4, 8, D, turn=(12, 0, 0))
    a.box("head", 0, 29, 2, 10, 9, 9, F)
    a.box("head", 0, 37.4, 1.4, 8, 1, 7, F)
    a.box("head", 0, 30, 6.4, 8, 7, 1, skin(S, 4.2), marks={"+z": art(["ssssssss", "ssssssss", "keesseek", "seossoes", "dssssssd", "ssssssss", "ssssssss"], K)})
    a.box("head", 0, 35, 6.4, 10, 2, 2, skin(S, 3.0))
    a.box("head", 0, 29, 8, 7, 4, 4, skin(S, 5), marks={"+z": art(["SnSSSnS", "SSSSSSS", "mmmmmmm", "sSSSSSs"], K), "+y": lambda u, v, w, h: None})
    for m in (1, -1):
        a.box("head", m * 6, 31, 2.2, 2, 5, 4, skin(S, 4.4), turn=(0, m * 28, 0), marks={"+z": lambda u, v, w, h: S[2] if 0 < v < 4 else None})
    for s, m in SIDES:
        x = m * 7.6
        a.box("arm_" + s, x, 17, 1, 5, 11, 6, F)
        a.box("arm_" + s, x + m * .2, 23, 1, 6, 5, 7, F, turn=(0, 0, m * -10))
        a.box("fore_" + s, x, 9, 1, 5, 10, 6, D)
        a.box("fore_" + s, x + m * .3, 11, .2, 5, 6, 7, F)
        hand(a, s, m, x, 5.5, 4, 6, S)
        a.box("leg_" + s, m * 3.6, 6.6, .3, 6, 8, 7, F)
        a.box("shin_" + s, m * 3.6, 2, .1, 5, 6, 6, D)
        foot(a, s, m, m * 3.7, 5, 8, S)
    return a


def gorilla(coat):
    C, S = shades(f"ape fur {coat}"), shades("gorilla skin")
    F, D, K = fur(C), fur(C, 2.2), tones(S)
    a = Ape(12, 5, 33, 5, 31, 12, 20, 7)
    # a silverback: its back grey on a black coat, only lighter on another
    silver, front = fur(shades("wolf coat") if coat == "black" else C, 4.0, rough=.8), fur(C, 2.8)

    def back(face, u, v, w, h, at, seed):
        return (silver if face == "-z" or (face == "+y" and at[2] < 0) else front)(face, u, v, w, h, at, seed)

    a.box("body", 0, 12, 0, 18, 18, 11, back)
    a.box("body", 0, 21, 1.6, 22, 11, 13, back, turn=(12, 0, 0))
    a.box("body", 0, 11.5, 2.2, 16, 10, 12, fur(C, 3.0))
    for m in (1, -1):
        a.box("body", m * 4.9, 23, 6.6, 9, 7, 3, skin(S, 2.6), turn=(10, m * 6, 0))
    a.box("body", 0, 30, 1, 15, 5, 9, back, turn=(16, 0, 0))
    a.box("head", 0, 33, 4.5, 11, 9, 10, fur(C, 2.7))
    a.box("head", 0, 40.5, 3, 7, 4, 8, fur(C, 3.0), turn=(-14, 0, 0))
    a.box("head", 0, 43.4, 1.6, 4, 2, 6, fur(C, 3.4), turn=(-20, 0, 0))
    a.box("head", 0, 33.4, 9.6, 9, 7, 1, skin(S, 3), marks={"+z": art(["ddddddddd", "keedddeek", "deodddoed", "sssssssss", "sssssssss", "sssssssss", "sssssssss"], {**K, "s": S[3], "d": S[2]})})
    a.box("head", 0, 38.4, 9.6, 11, 2, 3, skin(S, 2.6))
    a.box("head", 0, 32.5, 11, 9, 4, 4, skin(S, 3.6), marks={"+z": art(["sssssssss", "sssssssss", "mmmmmmmmm", "sssssssss"], {**K, "s": S[3]})})
    a.box("head", 0, 35.8, 11.2, 6, 2, 3, skin(S, 3), marks={"+z": art(["hssssh", "snnnns"], {**K, "n": S[0], "h": S[5], "s": S[4]})})
    for m in (1, -1):
        a.box("head", m * 5.8, 35.5, 4, 1, 3, 2, skin(S, 3.4))
    for s, m in SIDES:
        x = m * 12.6
        a.box("arm_" + s, x, 19, 1.5, 7, 13, 8, F)
        a.box("arm_" + s, x, 25.5, 1.5, 8, 7, 10, fur(C, 3.4), turn=(0, 0, m * -14))
        a.box("fore_" + s, x, 9.5, 1.5, 7, 12, 8, D)
        a.box("fore_" + s, x + m * .3, 11.5, .8, 8, 7, 9, F)
        hand(a, s, m, x, 6, 6, 8, S, z=1.5)
        a.box("leg_" + s, m * 5, 6, .5, 9, 8, 10, F)
        a.box("shin_" + s, m * 5, 2, .3, 7, 6, 8, D)
        foot(a, s, m, m * 5.2, 7, 10, S)
    return a


def orangutan(coat):
    C, S = shades(f"ape fur {coat}"), shades("orangutan skin")
    K = tones(S)
    L = fur(C, 3.4, rough=1.25, clump=(1.8, 8))
    hang = fur(C, 2.7, rough=1.35, clump=(1.6, 9))
    a = Ape(12, 3.8, 29, 3, 28, 8.6, 17, 7)
    a.box("body", 0, 12, 0, 14, 16, 9, L)
    a.box("body", 0, 11, 1.2, 15, 10, 11, fur(C, 3.7, rough=1.1))
    a.box("body", 0, 21.5, .8, 16, 7, 10, L, turn=(10, 0, 0))
    a.box("body", 0, 25.5, .3, 12, 5, 8, hang, turn=(14, 0, 0))
    a.box("head", 0, 29, 2.6, 10, 10, 9, L)
    a.box("head", 0, 38.2, 1.8, 7, 2, 6, L)
    # the face plate with its cheek pads, wide as a shovel
    a.box("head", 0, 30, 7, 9, 8, 1, skin(S, 4), marks={"+z": art(["ddddddddd", "sssssssss", "keesssees", "seosssoes", "dssssssd", "sssssssss"], K)})
    for m in (1, -1):
        a.box("head", m * 6.1, 28.7, 6, 4, 9, 2, skin(S, 2.7), turn=(0, m * -16, 0), marks={"+z": lambda u, v, w, h: S[1] if v in (0, h - 1) else None})
    a.box("head", 0, 29, 8.6, 7, 5, 4, skin(S, 4.6), marks={"+z": art(["SnnSnnS", "SSSSSSS", "mmmmmmm", "SSSSSSS", "sssssss"], K)})
    a.box("head", 0, 26, 7.2, 5, 4, 3, fur(C, 4.4, rough=1.2), turn=(8, 0, 0))
    for s, m in SIDES:
        x = m * 9
        a.box("arm_" + s, x, 16, 1, 5, 13, 7, L)
        a.box("arm_" + s, x + m * .2, 23, 1, 6, 6, 8, L, turn=(0, 0, m * -10))
        a.box("arm_" + s, x + m * .3, 12.5, -1.4, 4, 13, 5, hang, turn=(7, 0, 0))
        a.box("fore_" + s, x, 7, 1, 5, 11, 7, L)
        a.box("fore_" + s, x + m * .3, 5.6, -1.6, 4, 11, 4, hang, turn=(8, 0, 0))
        hand(a, s, m, x, 3.5, 4, 7, S)
        a.box("leg_" + s, m * 4, 6, .4, 7, 7, 8, L)
        a.box("leg_" + s, m * 4.2, 4.6, -.6, 7, 6, 8, hang)
        a.box("shin_" + s, m * 4, 2, .2, 5, 6, 7, hang)
        foot(a, s, m, m * 4.2, 5, 9, S)
    return a


def mandrill(coat):
    C, S = shades(f"ape fur {coat}"), shades("mandrill skin")
    F, D, K = fur(C), fur(C, 2.2), tones(S)
    R, B, Y = between((90, 14, 20), (240, 90, 80)), between((18, 40, 110), (130, 180, 240)), between((110, 74, 20), (250, 214, 110))
    nose = {"R": R[4], "b": B[4], "n": R[0], "m": R[1], "y": Y[5]}

    def ridges(u, v, w, h):
        return B[5] if v in (0, 2) else B[2] if v < 4 else None

    a = Ape(14, 3.4, 29, 3, 27, 7.6, 18.5, 8)
    mane = fur(C, 4.2, rough=1.2)
    a.box("body", 0, 14, 0, 12, 13, 9, F)
    a.box("body", 0, 21, 1.2, 14, 7, 11, mane, turn=(12, 0, 0))
    a.box("body", 0, 25, .6, 13, 5, 10, mane, turn=(18, 0, 0))
    a.box("body", 0, 15, -4.4, 8, 5, 2, skin(R, 4))
    a.box("body", 0, 19, -6.4, 2, 6, 2, F, turn=(-28, 0, 0))
    a.box("head", 0, 29, 2.8, 11, 9, 10, F)
    a.box("head", 0, 37, 1.8, 8, 3, 8, mane, turn=(-10, 0, 0))
    for m in (1, -1):
        a.box("head", m * 5.4, 28, 2.2, 3, 8, 8, mane, turn=(0, 0, m * 8))
    a.box("head", 0, 32, 7.8, 8, 5, 1, skin(S, 3.6), marks={"+z": art(["dddddddd", "deossoed", "deessees", "ssssssss"], K)})
    a.box("head", 0, 36.2, 7.7, 9, 2, 2, F)
    a.box("head", 0, 28.6, 11, 6, 5, 8, skin(B, 4), marks={"+z": art(["bRRRRb", "bRnnRb", "bRRRRb", "mmmmmm", "yyyyyy"], nose), "+y": lambda u, v, w, h: R[4] if u in (2, 3) else B[5 if u in (0, 5) else 2 + 2 * (u % 2)], "+x": ridges, "-x": ridges})
    a.box("head", 0, 25.6, 9, 5, 4, 4, fur(Y, 4.5, rough=1), turn=(14, 0, 0))
    for s, m in SIDES:
        x = m * 8
        a.box("arm_" + s, x, 17.5, 1, 5, 11, 7, F)
        a.box("arm_" + s, x, 22.5, 1, 6, 6, 8, mane, turn=(0, 0, m * -12))
        a.box("fore_" + s, x, 10, 1, 4, 10, 6, F)
        hand(a, s, m, x, 6.5, 4, 6, S)
        a.box("leg_" + s, m * 3.7, 7, .3, 6, 8, 8, F)
        a.box("shin_" + s, m * 3.7, 2, .1, 5, 7, 6, D)
        foot(a, s, m, m * 3.8, 5, 9, S)
    return a


CLOTH = {
    "": ((74, 26, 30), (206, 96, 80)),
    " ochre": ((92, 60, 22), (222, 176, 92)),
    " blue": ((28, 40, 66), (124, 158, 196)),
    " grey": ((58, 52, 50), (186, 176, 162)),
}


def cloth(ramp, mend, base=4.0):
    """Woven cloth in long folds, mended: here and there a square of another cloth, its stitches light round it."""
    def f(face, u, v, w, h, at, seed):
        x, y, z = at
        a = z if face[1] == "x" else x
        k = base + 1.5 * (noise(a / 2.1 + seed * 3.7, y / 19) - .5) * 2 + (chance(seed, face, u, v) - .5) * .6 + {"+y": 1, "-y": -2}.get(face, 0)
        i, j = math.floor(a / 5 + .3 * seed), math.floor(y / 6)
        if face[1] != "y" and chance("mend", i, j, seed) < .16:
            p, q = a + 1.5 * seed - 5 * i, y - 6 * j
            if q % 6 < 1 and math.floor(a) % 2 == 0:
                return ramp[7]
            return pick(mend, k)
        if face[1] != "y" and v == h - 1:
            k -= 1.2
        return pick(ramp, k)
    return f


def indigenti(kind):
    """One of the Indigenti (docs/design/lore.md): over two metres, thin, long in the arm and the neck, in cloth mended many times."""
    C, S, B = between(*CLOTH[kind]), between((44, 46, 60), (206, 206, 214)), shades("copper nugget")
    others = [k for k in CLOTH if k != kind]
    M = between(*CLOTH[others[len(kind) % len(others)]])
    F, D, K = cloth(C, M), cloth(between(*(tuple(int(v * .72) for v in c) for c in CLOTH[kind])), M, 3.6), {"e": P["eye r1"], "o": B[6], "s": S[4], "S": S[5], "d": S[2], "m": S[1], "h": S[6]}
    T = skin(S, 4.4)
    a = Ape(30, 2.9, 53, .6, 49, 5.6, 38, 16)
    a.top = TOP.replace("A player's look", "One of the Indigenti").replace("the ape's parts for the `ape` row's walk", "the parts for the `indigenti` rows' walk")
    # a narrow trunk, a mantle over the shoulders, a sash and a long apron before and behind
    a.box("body", 0, 30, 0, 9, 19, 6, F)
    a.box("body", 0, 44, 0, 13, 6, 8, D)
    a.box("body", 0, 49, .2, 9, 3, 7, D)
    a.box("body", 0, 33, 0, 10, 3, 7, cloth(M, C, 3.4))
    a.box("body", 0, 20, 3.8, 6, 14, 1, F)
    a.box("body", 0, 20, -3.8, 6, 14, 1, F)
    a.box("body", 2.6, 28, 4.1, 2, 6, 1, cloth(M, C, 4.6))
    a.box("body", 0, 45, 4.1, 3, 3, 1, skin(B, 4.5), marks={"+z": art([".h.", "hoh", ".h."], {"h": B[3], "o": B[7]})})
    a.box("body", 0, 51, .4, 3, 3, 3, T)
    # a long head under a cowl
    a.box("head", 0, 53, .8, 6, 11, 6, T, marks={"+z": art(["SShhSS", "SShhSS", "dSSSSd", "eeSSee", "eoSSoe", "sSSSSs", "sSssSs", "sSSSSs", "ssmmss", "dSSSSd", "ddssdd"], K)})
    a.box("head", 0, 57.6, 4, 1, 2, 1, skin(S, 5))
    a.box("head", 0, 61.6, 0, 8, 4, 7, D)
    a.box("head", 0, 53.6, -2.6, 8, 9, 3, D)
    for m in (1, -1):
        a.box("head", m * 3.7, 55, -.4, 1, 8, 5, D)
    for s, m in SIDES:
        x = m * 6.2
        a.box("arm_" + s, x, 37, 0, 4, 13, 5, F)
        a.box("fore_" + s, x, 29, 0, 4, 9, 5, D)
        a.box("fore_" + s, x, 25, 0, 2, 5, 3, T)
        a.box("fore_" + s, x, 26, 0, 3, 1, 4, skin(B, 4.4))
        a.box("fore_" + s, x, 20.6, 0, 2, 5, 4, skin(S, 3.8))
        for i in range(3):
            a.box("fore_" + s, x, 17.4 + .3 * (i % 2), -1.3 + 1.3 * i, 1, 4, 1, skin(S, 3.8 if i % 2 else 3))
        a.box("leg_" + s, m * 2.9, 15, 0, 5, 16, 6, F)
        a.box("shin_" + s, m * 2.9, 8, 0, 5, 9, 6, D)
        a.box("shin_" + s, m * 2.9, 1.4, 0, 3, 8, 3, cloth(M, C, 3))
        a.box("shin_" + s, m * 2.9, 0, 1.2, 4, 2, 8, skin(B, 1.6))
    return a


KINDS = {"chimp": chimp, "gorilla": gorilla, "orangutan": orangutan, "mandrill": mandrill}

if __name__ == "__main__":
    for kind in sys.argv[1:] or [*KINDS, "indigenti"]:
        if kind == "indigenti":
            for c in CLOTH:
                indigenti(c).save(f"indigenti{c}")
            continue
        for coat in COATS:
            a = KINDS[kind](coat)
            a.save(f"ape {kind} {coat}")
        print(kind, sum(len(p["boxes"]) for p in a.parts.values()), "boxes")
