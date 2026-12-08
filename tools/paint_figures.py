#!/usr/bin/env python3
"""Paint the figures (ADR 0116): the ape, boar, deer, hare and snake, the furnace and the leaf as painted boxes at
32 px a metre (a voxel 4 px), from data/palette.toml's colours only (ADR 0081). Every file goes on data/drafts.txt.

    python -I tools/paint_figures.py

Each model's file is rewritten in place: every part keeps its name, parent, at, pivot, box, clips, points and
states (the walk rig, the bare arm and the furnace's life read them); its voxels become empty and its surface is
`[[part.boxes]]` filling the volume its voxels filled, plus small boxes where a part is not a plain box (snouts,
ears, tusks, fingers, feet, tails). The house style of tools/paint_clutter.py: rich eight-tone ramps, dark at the
root and in shade, lit on top, no painted outlines, calm. A recipe here is `paint(s)` over a pixel `s` that knows
its face and where it is in its part (pixels), so features (eyes, a chest) are placed in 3D.
"""
import re
import sys
import tomllib
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402  the Model's net, the ramps, the palette, one source
from paint_clutter import DATA, OUT, R, rnd  # noqa: E402
from paint_textures import Palette, rich_rgb, to8, turned  # noqa: E402

W = 128  # the painting's width (a painting has no size limit since ADR 0323)
MAX_SIDE = 63  # a box over 63 px a side is not drawn on the instance path (ADR 0114)
RAMPS = {
    "ape fur": rich_rgb(20, 0.62, 0.0), "ape skin": rich_rgb(26, 0.6, 0.12),
    "boar bristle": rich_rgb(24, 0.32, -0.05), "boar snout": rich_rgb(8, 0.38, 0.12), "tusk": rich_rgb(45, 0.28, 0.30),
    "deer coat": rich_rgb(30, 0.62, 0.05), "deer pale": rich_rgb(38, 0.28, 0.26),
    "wolf coat": rich_rgb(30, 0.10, -0.02), "wolf pale": rich_rgb(36, 0.14, 0.24), "wolf eye": rich_rgb(44, 0.95, 0.2),
    "hare fur": rich_rgb(32, 0.26, 0.05), "hare pale": rich_rgb(40, 0.12, 0.32), "hare pink": rich_rgb(355, 0.45, 0.22),
    "snake scale": rich_rgb(95, 0.55, 0.02), "snake belly": rich_rgb(60, 0.38, 0.22),
    "fish scale": rich_rgb(150, 0.30, 0.04), "fish belly": rich_rgb(55, 0.10, 0.34), "fish fin": rich_rgb(18, 0.55, 0.06),
    "hearth stone": rich_rgb(25, 0.08, 0.06), "ember": rich_rgb(22, 1.0, 0.12), "door copper": rich_rgb(20, 0.72, 0.05),
    "eye": rich_rgb(30, 0.15, -0.03),
    # the players' looks (`look`): five coats, each species' own skin, the mandrill's face
    "ape fur brown": rich_rgb(22, 0.55, -0.02), "ape fur black": rich_rgb(30, 0.08, -0.10),
    "ape fur ginger": rich_rgb(22, 0.88, 0.05), "ape fur white": rich_rgb(40, 0.12, 0.30),
    "ape fur blue": turned(rich_rgb(55, 0.60, 0.0), 160),  # a ramp of one hue: rich_rgb warms its lights to green
    "gorilla skin": rich_rgb(20, 0.10, -0.03), "chimp skin": rich_rgb(22, 0.42, 0.17),
    "orangutan skin": rich_rgb(22, 0.30, -0.01), "mandrill skin": rich_rgb(15, 0.20, -0.02),
    "mandrill red": turned(rich_rgb(55, 0.85, 0.04), -52), "mandrill blue": turned(rich_rgb(55, 0.75, 0.04), 158),
}


def ramps():
    pal = Palette(DATA / "palette.toml")
    for base, tones in RAMPS.items():
        for i, c in enumerate(tones):
            if not pal.rgb(f"{base} r{i + 1}"):
                pal.add(f"{base} r{i + 1}", to8(c), f"{base} rich")
    if pal.added:
        pal.save()
    pc.PAL.update({r["name"]: r["rgb"] for r in pal.rows})


class S:
    """One painted pixel: its face (+x -x top bottom +z -z), where it is in its box (`q`) and in its part (`p`),
    pixels, and its box's size."""
    __slots__ = ("f", "q", "p", "size")

    def __init__(self, f, q, p, size):
        self.f, self.q, self.p, self.size = f, q, p, size

    def up(self):
        """0 at the box's foot, 1 at its top."""
        return self.q[1] / max(1, self.size[1])


FACES = ["+x", "-x", "top", "bottom", "+z", "-z"]


class Figure(pc.Model):
    """pc.Model's net, its boxes per named part, packed tallest first into one painting."""

    def __init__(self, name):
        super().__init__(name, W)
        self.want = []  # (part, at, size, paint)
        self.parts = {}
        self.quads = 0
        self.base = ""  # a new model's file before its boxes (its rig, points, states)
        self.own = False  # True: the rig is `base` every run (the looks), not the file's

    def add(self, part, at, size, paint):
        assert max(size) <= MAX_SIDE, f"{self.name} {part}: a box {size} over {MAX_SIDE} px; split it"
        self.want.append((part, at, size, paint))

    def lay(self):
        for part, at, size, paint in sorted(self.want, key=lambda b: -(b[2][2] + b[2][1])):
            n = len(self.boxes)
            self.box3(at, size, paint)
            self.parts.setdefault(part, []).append(self.boxes[n])
        assert self.y + self.row <= W, f"{self.name}: the painting is {self.y + self.row} px high, over {W}"

    def box3(self, at, size, paint):
        sx, sy, sz = size
        nw, nh = 2 * (sx + sz), sz + sy
        if self.x + nw > self.w:
            self.x, self.y, self.row = 0, self.y + self.row, 0
        u, v = self.x, self.y
        self.x += nw
        self.row = max(self.row, nh)
        self.boxes.append((at, size, (0, 0, 0), (u, v)))
        # the net (crates/engine/src/models.rs `Bx::rects`) and each face's corner and edges (`Bx::pixel_quads`)
        rects = [(u + sz + sx, v + sz, sz, sy), (u, v + sz, sz, sy), (u + sz, v, sx, sz), (u + sz + sx, v, sx, sz), (u + sz, v + sz, sx, sy), (u + 2 * sz + sx, v + sz, sx, sy)]
        frames = [((sx, sy, sz), (0, 0, -sz), (0, -sy, 0)), ((0, sy, 0), (0, 0, sz), (0, -sy, 0)), ((0, sy, 0), (sx, 0, 0), (0, 0, sz)),
                  ((0, 0, sz), (sx, 0, 0), (0, 0, -sz)), ((0, sy, sz), (sx, 0, 0), (0, -sy, 0)), ((sx, sy, 0), (-sx, 0, 0), (0, -sy, 0))]
        thin = [a for a in range(3) if size[a] == 0]
        for k, ((x0, y0, w, h), (o, eu, ev)) in enumerate(zip(rects, frames)):
            if thin and k != 2 * thin[0]:
                continue
            for y in range(h):
                for x in range(w):
                    q = tuple(o[a] + eu[a] * (x + 0.5) / w + ev[a] * (y + 0.5) / h for a in range(3))
                    c = paint(S(FACES[k], q, tuple(q[a] + at[a] for a in range(3)), size))
                    if c:
                        self.cells[(x0 + x, y0 + y)] = pc.rgb(c)
                        self.quads += 2 if thin else 1

    def write(self):
        """The model's own file with its voxels emptied and its boxes after each part's voxels."""
        self.lay()
        path = OUT / f"{self.name}.toml"
        text = (path.read_text(encoding="utf-8") if path.exists() and not self.own else self.base).replace("\r\n", "\n")
        text = re.sub(r"\n\[\[part\.boxes\]\]\n(?:[a-z]+ = .*\n)*", "\n", text)  # a run before
        sizes = {p["name"]: p["box"] for p in tomllib.loads(text)["part"]}
        assert set(self.parts) <= set(sizes), f"{self.name}: boxes on parts it lacks: {set(self.parts) - set(sizes)}"

        def part(m):
            name = m.group("n")
            sx, sy, sz = sizes[name]
            grid = "\n\n".join("\n".join("." * sx for _ in range(sz)) for _ in range(sy))
            out = m.group("head") + f'voxels = """\n{grid}\n"""\n'
            for at, size, _, uv in self.parts.get(name, []):
                out += f"\n[[part.boxes]]\nat = [{', '.join(str(float(a)) for a in at)}]\nsize = [{', '.join(map(str, size))}]\nuv = [{uv[0]}, {uv[1]}]\n"
            return out
        text, n = re.subn(r'(?P<head>\[\[part\]\]\nname = "(?P<n>[^"]+)"\n(?:(?!voxels)[a-z]+ = .*\n)*)voxels = (?:"""\n(?:.*\n)*?"""|"[^"\n]*")\n', part, text)
        assert n == len(sizes), f"{self.name}: {n} parts rewritten of {len(sizes)}"
        note = "# Painted boxes at 32 px a metre (ADR 0116), made by tools/paint_figures.py; the voxels stay empty."
        if note not in text:
            lines = text.split("\n")
            k = next(i for i, l in enumerate(lines) if not l.startswith("#"))
            text = "\n".join(lines[:k] + [note] + lines[k:])
        text = re.sub(r"\n{3,}", "\n\n", text)
        path.write_text(text, encoding="utf-8", newline="\n")
        img = Image.new("RGBA", (self.w, max(1, self.y + self.row)), (0, 0, 0, 0))
        for (x, y), c in self.cells.items():
            img.putpixel((x, y), c)
        img.save(OUT / f"{self.name}.png")
        print(f"{self.name}: {len(self.boxes)} boxes, {self.quads} quads, painting {img.size[0]} x {img.size[1]}")
        return [f"data/models/{self.name}.toml", f"data/models/{self.name}.png"]


# ---------------------------------------------------------------- recipes

def coat(ramp, seed, base=3.0, top=2.4, streak=0.45, h=None, rim=0.0):
    """Fur or hide (`h`: a part-wide height to shade by, so stacked boxes share one gradient): lit on top, from shade at a box's foot to light at its top, soft strands down the sides; `rim` darkens a side's outer pixels so the box reads round."""
    def p(s):
        if rim and s.f not in ("top", "bottom"):
            a, w = (s.q[0], s.size[0]) if s.f in ("+z", "-z") else (s.q[2], s.size[2])
            if min(a, w - a) < 1:
                return R(ramp, q(s) - rim)
        return R(ramp, q(s))

    def q(s):
        x, y, z = (int(v) for v in s.p)
        n = (rnd(seed, s.f, x, y, z) - 0.5) * 0.9
        if s.f == "top":
            t = base + top + (rnd(seed, "t", x // 2, z // 2) - 0.5) * streak
        elif s.f == "bottom":
            t = base - 1.2
        else:
            t = base - 0.8 + 2.0 * (s.p[1] / h if h else s.up()) + (rnd(seed, "st", x, z, y // 3) - 0.5) * streak * 1.6
        return t + n * 0.3
    return p


def over(base, *rules):
    """`base` with features on top: each rule a function of the pixel giving a colour or None."""
    def p(s):
        for r in rules:
            c = r(s)
            if c:
                return c
        return base(s)
    return p


def eye(face, cx, cy, r=1.0, glint=True):
    """A dark eye on `face` centred at (cx, cy) in the face's own two axes (x or z across, y up), with a glint."""
    def p(s):
        if s.f != face:
            return None
        a = s.p[0] if face in ("+z", "-z") else s.p[2]
        if abs(a - cx) <= r and abs(s.p[1] - cy) <= r:
            return R("eye", 6 if glint and a < cx and s.p[1] > cy else 0.5)
        return None
    return p


def ape(m):
    fur, skin = coat("ape fur", "ape"), coat("ape skin", "ape skin", base=3.4, streak=0.3)
    # body 16 x 16 x 8: a lighter chest on the front
    chest = lambda s: R("ape skin", 2.6 + 2.0 * s.up() + (rnd("ch", int(s.p[0]), int(s.p[1])) - 0.5) * 0.6) if s.f == "+z" and 3 <= s.p[0] <= 13 and 3 <= s.p[1] <= 13 and (s.p[0] - 8) ** 2 / 30 + (s.p[1] - 9) ** 2 / 45 < 1 else None
    m.add("body", (0, 0, 0), (16, 16, 8), over(fur, chest))
    # head 16 x 12 x 12: a pale face with eyes under a dark brow, a muzzle with nostrils and a mouth, ears at the sides
    def face(s):
        if s.f != "+z":
            return None
        x, y = s.p[0], s.p[1]
        if 7 <= y <= 8 and 2.5 <= x <= 13.5 and not 6.5 <= x <= 9.5:
            return R("ape fur", 0.8)  # the brow
        if (x - 8) ** 2 / 36 + (y - 4.5) ** 2 / 20 > 1 and y < 7:
            return None
        if y >= 9:
            return None
        return R("ape skin", 3.2 + 0.25 * y + (rnd("face", int(x), int(y)) - 0.5) * 0.4)
    eyes = lambda s: (eye("+z", 4.5, 5.5, 1.0)(s) or eye("+z", 11.5, 5.5, 1.0)(s))
    m.add("head", (0, 0, 0), (16, 12, 12), over(fur, eyes, face))
    muzzle = lambda s: (R("ape skin", 0.6) if s.f == "+z" and (abs(s.p[1] - 3.5) < 0.6 and abs(s.p[0] - 8) < 3 or s.p[1] > 4.5 and s.p[1] < 5.5 and s.p[0] in (6.5, 9.5)) else None)
    m.add("head", (4, 1, 12), (8, 5, 2), over(skin, muzzle, lambda s: R("ape skin", 4.5) if s.f == "top" else None))
    for x in (-2, 16):
        m.add("head", (x, 5, 5), (2, 4, 3), over(fur, lambda s: R("ape skin", 2.5) if s.f in ("+z", "-z") else None))
    # arms 4 x 20 x 8: a furred forearm to a cuff, a palm, four fingers along z and a thumb in front
    for arm, inner in (("arm_l", "-x"), ("arm_r", "+x")):
        hand = "fore" + arm[3:]
        m.add(arm, (-0.5, 14, -0.5), (5, 6, 9), fur)  # the upper arm over the elbow at 14 px
        m.add(hand, (0, 8, 0), (4, 7, 8), fur)
        knuckles = lambda s, inner=inner: R("ape skin", 4.8) if s.f not in (inner, "bottom") and s.q[1] < 1.2 and int(s.p[2]) % 2 == 0 else None
        m.add(hand, (0, 3, 0), (4, 5, 8), over(coat("ape skin", arm, base=2.6, streak=0.2), knuckles))
        for k in range(4):
            m.add(hand, (0.5, 0, k * 2), (3, 3, 2), over(coat("ape skin", (arm, k), base=2.4 - 0.2 * k, streak=0.2), lambda s: R("ape skin", 5) if s.f == "bottom" else None))
        tx = 3 if inner == "+x" else -1
        m.add(hand, (tx, 3.5, 5.5), (2, 3, 2), coat("ape skin", (arm, "thumb"), base=3.0, streak=0.2))
    # legs 8 x 16 x 8: fur to the ankle, a long dark foot with its toes forward
    for leg in ("leg_l", "leg_r"):
        shin = "shin" + leg[3:]
        m.add(leg, (-0.5, 10, -0.5), (9, 6, 9), fur)  # the thigh over the knee at 10 px
        m.add(shin, (0, 3, 0), (8, 8, 8), fur)
        toes = lambda s: R("ape skin", 1.0) if s.f in ("+z", "top") and s.p[2] > 9 and int(s.p[0]) % 2 == 1 else None
        m.add(shin, (0, 0, -1), (8, 3, 11), over(coat("ape skin", (leg, "foot"), base=2.0, top=1.6, streak=0.2), toes))


# ---------------------------------------------------------------- the players' looks: species x coats

# Per species: the rig in voxels and the painted sizes in pixels (4 a voxel). body (box, painted); head (box, at in
# the body's voxels, painted); arm (length in voxels, thickness, depth px); leg (length in voxels, width, depth,
# gap px between the legs); face (the skin's ellipse on the head's front: rx, ry, centre y); eyes (half apart, y);
# chest (the skin's two pecs or None: rx, ry, centre y, half apart); `extra` the species' own boxes.
SPECIES = {
    "gorilla": dict(skin="gorilla skin", body=((6, 6, 3), (22, 22, 12)), head=((4, 3, 3), (1, 5, 1), (16, 11, 12)),
                    arm=(8, 6, 8), leg=(3, 8, 9, 2), face=(6.0, 4.0, 4.0), eyes=(3.2, 6.0), chest=None),
    "chimp": dict(skin="chimp skin", body=((4, 4, 2), (12, 16, 7)), head=((4, 3, 3), (0, 4, 0), (12, 11, 11)),
                  arm=(6, 4, 6), leg=(3, 6, 7, 1), face=(5.0, 5.5, 4.5), eyes=(2.5, 6.0), chest=None),
    "orangutan": dict(skin="orangutan skin", body=((4, 4, 3), (12, 16, 10)), head=((4, 3, 3), (0, 4, 0), (12, 11, 10)),
                      arm=(8, 4, 8), leg=(4, 5, 8, 1), face=(4.0, 5.0, 5.0), eyes=(1.8, 6.5), chest=None),
    "mandrill": dict(skin="mandrill skin", body=((4, 4, 2), (16, 15, 8)), head=((4, 3, 3), (0, 4, 0), (12, 11, 10)),
                     arm=(5, 4, 8), leg=(4, 7, 8, 0), face=(4.0, 3.5, 6.5), eyes=(2.2, 7.0), chest=None),
}
COATS = ["brown", "black", "ginger", "white", "blue"]


def joints(sp):
    """The painted arm's and leg's lengths and joints in px (hand and foot at y 0), and their middles in z."""
    (bx, by, bz), (bw, bh, bd) = sp["body"]
    alen, _, ad = sp["arm"]
    llen, _, ld, _ = sp["leg"]
    al, ll = bh - 4 * by + 4 * alen, 4 * llen  # wrist at 8 px, ankle at 3
    elbow, knee = round((8 + al) / 2), round((3 + ll) / 2)
    az = (4 * bz - ad) / 2 - 4 * ((bz - 2) // 2)
    lz = (4 * bz - ld) / 2 - 4 * ((bz - 2) // 2)
    return dict(al=al, ll=ll, elbow=elbow, knee=knee, az=az, lz=lz, amid=az + ad / 2, lmid=lz + ld / 2)


def rig(sp):
    """A look's file before its boxes: the ape's ten parts and parents (a forearm under each arm, a shin under each leg), sized and placed from the species' table."""
    (bx, by, bz), _ = sp["body"]
    hb, hat, _ = sp["head"]
    alen, llen = sp["arm"][0], sp["leg"][0]
    assert bx % 2 == 0 and by - alen >= -llen, "legs meet under the middle; the hands stay above the feet"
    assert 2 * hat[0] + hb[0] == bx, "the head sits over the body's middle"
    az = (bz - 2) // 2
    j = joints(sp)
    fore = (0.5, j["elbow"] / 4, j["amid"] / 4)
    shin = (1, j["knee"] / 4, j["lmid"] / 4)
    parts = [("body", "", (2, llen, 3), (bx / 2, 0, bz / 2), (bx, by, bz)),
             ("head", "body", hat, (hb[0] / 2, 0, hb[2] / 2), hb),
             ("arm_l", "body", (bx, by - alen, az), (0.5, alen, 1), (1, alen, 2)),
             ("fore_l", "arm_l", (0, 0, 0), fore, (1, alen, 2)),
             ("arm_r", "body", (-1, by - alen, az), (0.5, alen, 1), (1, alen, 2)),
             ("fore_r", "arm_r", (0, 0, 0), fore, (1, alen, 2)),
             ("leg_l", "body", (bx // 2, -llen, az), (1, llen, 1), (2, llen, 2)),
             ("shin_l", "leg_l", (0, 0, 0), shin, (2, llen, 2)),
             ("leg_r", "body", (bx // 2 - 2, -llen, az), (1, llen, 1), (2, llen, 2)),
             ("shin_r", "leg_r", (0, 0, 0), shin, (2, llen, 2))]
    num = lambda v: f"[{', '.join(f'{x:g}' for x in v)}]"
    text = ("# A player's look (Claude's, listed in data/drafts.txt), made with its rig by tools/paint_figures.py `look`:\n"
            "# the ape's parts for the `ape` row's walk, facing +z. Format: docs/design/studio-tools.md \"Models\".\n"
            'colours = ["copper dark", "copper", "dirt dark", "dirt light"]\n')
    for name, parent, at, pivot, box in parts:
        text += f'\n[[part]]\nname = "{name}"\nparent = "{parent}"\nat = {num(at)}\npivot = {num(pivot)}\nbox = {num(box)}\nvoxels = ""\n'
    return text


def look(m, species, fur_ramp):
    """A player's look: the ape's figure in a species' proportions (`SPECIES`) and a coat's ramp."""
    sp = SPECIES[species]
    skin_ramp = sp["skin"]
    m.base, m.own = rig(sp), True
    shag = 0.9 if species == "orangutan" else 0.45
    fur = coat(fur_ramp, (species, "fur"), streak=shag, rim=0.6)
    skin = lambda seed, base=3.0: coat(skin_ramp, (species, seed), base=base, streak=0.25)
    (bx, by, bz), (bw, bh, bd) = sp["body"]
    ox, oz = (4 * bx - bw) / 2, (4 * bz - bd) / 2  # the painted body's corner in the body part
    bfur = coat(fur_ramp, (species, "fur"), streak=shag, h=bh, rim=0.6)  # one gradient up the body and its rounded shoulders
    # body: a bare chest where the species has one
    ch = sp["chest"]
    chest = (lambda s: R(skin_ramp, 2.2 + 2.0 * s.up() + (rnd(species, "ch", int(s.p[0]), int(s.p[1])) - 0.5) * 0.6)
             if s.f == "+z" and (abs(s.q[0] - bw / 2) - ch[3]) ** 2 / ch[0] ** 2 + (s.q[1] - ch[2]) ** 2 / ch[1] ** 2 < 1 else None) if ch else (lambda s: None)
    rump = lambda s: (R("mandrill red" if abs(s.q[0] - bw / 2) < 2.5 and s.q[1] < 3 else "mandrill blue", 2.5 + 2.5 * s.up() + rnd("rump", int(s.p[0]), int(s.p[1])) - 0.5)
                      if species == "mandrill" and s.f == "-z" and (s.q[0] - bw / 2) ** 2 / 25 + (s.q[1] - 3) ** 2 / 16 < 1 else None)
    m.add("body", (ox, 0, oz), (bw, bh - 2, bd), over(bfur, chest, rump))
    m.add("body", (ox + 1, bh - 2, oz + 1), (bw - 2, 2, bd - 2), bfur)  # the shoulders rounded in a step
    # head: the skin's face under a dark brow, two eyes; its corner (hx, hz) in the head part
    hb, _, (hw, hh, hd) = sp["head"]
    hx, hz = (4 * hb[0] - hw) / 2, (4 * hb[2] - hd) / 2
    frx, fry, fcy = sp["face"]
    ex, ey = sp["eyes"]
    c = hw / 2

    def face(s):
        if s.f != "+z":
            return None
        x, y = s.q[0], s.q[1]
        if abs(y - (ey + 1.5)) < 1 and abs(x - c) < ex + 2.5 and not (species != "gorilla" and abs(x - c) < 1):
            return R(fur_ramp if species != "gorilla" else skin_ramp, 0.8)  # the brow
        if (x - c) ** 2 / frx ** 2 + (y - fcy) ** 2 / fry ** 2 < 1:
            return R(skin_ramp, 3.0 + 0.2 * y + (rnd(species, "face", int(x), int(y)) - 0.5) * 0.4)
        return None
    eyes = lambda s: (eye("+z", hx + c - ex, ey, 0.9)(s) or eye("+z", hx + c + ex, ey, 0.9)(s))
    if species == "gorilla":  # the crest is the head itself: one coat, shaded by the part's height, stepping up 1 px to the back
        hfur = coat(fur_ramp, (species, "fur"), streak=0.45, h=hh + 4)
        m.add("head", (hx, 0, hz), (hw, hh, hd), over(hfur, eyes, face))
    else:
        hfur = coat(fur_ramp, (species, "fur"), streak=shag, h=hh + 1, rim=0.6)
        m.add("head", (hx, 0, hz), (hw, hh, hd), over(hfur, eyes, face))
        m.add("head", (hx + 1, hh, hz + 1), (hw - 2, 1, hd - 2), hfur)  # the skull rounded in a step
    front = hz + hd
    if species in ("gorilla", "mandrill"):  # small ears at the eyes' height
        for x in (hx - 1, hx + hw):
            m.add("head", (x, ey - 2, hz + hd / 2 - 1), (1, 3, 2), skin(("ear", x), 2.2))
    nostrils = lambda s: R(skin_ramp, 0.5) if s.f == "+z" and abs(s.q[1] - s.size[1] + 1.5) < 0.6 and abs(abs(s.q[0] - s.size[0] / 2) - 1.2) < 0.6 else None
    mouth = lambda s: R(skin_ramp, 0.6) if s.f == "+z" and abs(s.q[1] - 1.2) < 0.5 and abs(s.q[0] - s.size[0] / 2) < s.size[0] / 2 - 1 else None
    if species == "gorilla":
        crest = coat(fur_ramp, (species, "fur"), streak=0.45, h=hh + 4)  # a narrow ridge along the skull's middle, in the head's coat
        m.add("head", (hx + c - 4, hh, hz), (8, 2, hd - 2), crest)  # a low ridge, behind the brow
        m.add("head", (hx + c - 4, hh + 2, hz), (8, 2, 6), crest)  # twice as high at the back at the back
        m.add("head", (hx + 1, 6.5, front), (hw - 2, 2, 1), skin("brow", 1.6))
        m.add("head", (hx + c - 4, 0.5, front), (8, 5, 2), over(skin("muzzle", 2.4), nostrils, mouth))
    elif species == "chimp":
        inner = lambda s: R(skin_ramp, 2.0) if s.f in ("+x", "-x") and 1 <= s.q[1] <= 4 and 0.5 <= s.q[2] <= 1.5 else None
        for x in (hx - 3, hx + hw):  # the big ears
            m.add("head", (x, 4, hz + 4), (3, 6, 2), over(skin(("ear", x), 3.6), inner))
        m.add("head", (hx + c - 3, 0, front), (6, 5, 3), over(skin("muzzle", 4.2), mouth, lambda s: R(skin_ramp, 5) if s.f == "top" else None))
    elif species == "orangutan":
        rim = lambda s: R(skin_ramp, 2.2) if s.f == "+z" and (s.q[0] < 0.8 or s.q[0] > s.size[0] - 0.8 or s.q[1] > s.size[1] - 0.8) else None
        for x in (hx - 2, hx + hw - 1):  # the thin cheek pads framing the face
            m.add("head", (x, 1.5, front - 1), (3, 7, 2), over(skin(("pad", x), 2.4), rim))
        m.add("head", (hx + c - 3, 0, front), (6, 4, 2), over(skin("muzzle", 3.0), mouth))
    elif species == "mandrill":
        def snout(s):
            x, y = s.q[0], s.q[1]
            if s.f == "top":
                return R("mandrill red", 3.6 + s.q[2] / 3 + (rnd("ridge", int(s.q[2])) - 0.5) * 0.6) if abs(x - 3) < 1.3 else R("mandrill blue", 4.6)
            if s.f in ("+x", "-x"):
                return R("mandrill blue", (2.0 if int(y) % 2 else 4.2) + 0.15 * s.q[2]) if y > 1.5 else R("mandrill skin", 2.0)
            if s.f == "+z":
                if y > 2.5:
                    return R("eye", 0.6) if y < 4 and abs(abs(x - 3) - 1.2) < 0.5 else R("mandrill red", 4.6)
                return R("mandrill skin", 1.4 if y > 1 else 0.8)
            return R("mandrill skin", 1.6)
        m.add("head", (hx + c - 3, 0.5, front), (6, 5, 7), snout)
        m.add("body", (ox + bw / 2 - 2, 3, oz - 5), (4, 4, 5), coat(fur_ramp, (species, "tail"), base=2.2))  # the short tail
    # arms: a furred arm to the wrist, a palm, the fingers along z, a thumb on the inside (as the ape's)
    alen, t, ad = sp["arm"]
    j = joints(sp)
    al, az, el = j["al"], j["az"], j["elbow"]  # hand (y 0) to shoulder (the painted body's top), the elbow between
    nf = min(4, ad // 2)
    armfur = coat(fur_ramp, (species, "arm"), base=2.4, h=al, rim=0.5)  # a shade darker than the body, a pixel out: the arm reads apart
    for arm, inner, x0 in (("arm_l", "-x", 1 - ox), ("arm_r", "+x", ox + 3 - t)):
        hand = "fore" + arm[3:]
        m.add(arm, (x0 - 0.5, el, az - 0.5), (t + 1, al - el, ad + 1), armfur)  # the upper arm, a pixel thicker
        m.add(hand, (x0, 8, az), (t, el + 1 - 8, ad), armfur)  # the forearm, into the upper arm so a bent elbow shows no gap
        if species == "orangutan":  # long shaggy hair over the upper arm
            m.add(arm, (x0 - (inner == "+x"), al * 0.4, az - 1), (t + 1, round(al * 0.55), ad + 2), coat(fur_ramp, (arm, "shag"), base=2.6, streak=1.6))
        knuckles = lambda s, inner=inner: R(skin_ramp, 4.6) if s.f not in (inner, "bottom") and s.q[1] < 1.2 and int(s.p[2]) % 2 == 0 else None
        m.add(hand, (x0, 3, az), (t, 5, ad), over(skin((arm, "palm"), 2.6), knuckles))
        for k in range(nf):
            m.add(hand, (x0 + 0.5, 0, az + k * (ad // nf)), (t - 1, 3, ad // nf), over(skin((arm, k), 2.4 - 0.2 * k), lambda s: R(skin_ramp, 5) if s.f == "bottom" else None))
        m.add(hand, (x0 + t - 1 if inner == "+x" else x0 - 1, 3.5, az + ad - 2.5), (2, 3, 2), skin((arm, "thumb"), 3.0))  # off the palm's bottom and back: no shared plane
    # legs: fur to the ankle, a long dark foot with its toes forward
    llen, lw, ld, gap = sp["leg"]
    lz, ll, kn = j["lz"], j["ll"], j["knee"]
    legfur = coat(fur_ramp, (species, "leg"), streak=shag, h=ll, rim=0.5)
    for leg, x0 in (("leg_l", gap / 2), ("leg_r", 8 - lw - gap / 2)):
        shin = "shin" + leg[3:]
        m.add(leg, (x0 - 0.5, kn, lz - 0.5), (lw + 1, ll - kn, ld + 1), legfur)  # the thigh, a pixel thicker
        m.add(shin, (x0, 3, lz), (lw, kn + 1 - 3, ld), legfur)  # the shin, into the thigh so a bent knee shows no gap
        toes = lambda s: R(skin_ramp, 1.0) if s.f in ("+z", "top") and s.q[2] > s.size[2] - 2 and int(s.p[0]) % 2 == 1 else None
        m.add(shin, (x0, 0, lz - 1), (lw, 3, ld + 3), over(coat(skin_ramp, (species, leg, "foot"), base=2.0, top=1.6, streak=0.2), toes))
    if species == "orangutan":
        belly = lambda s: R(fur_ramp, 3.4 + 2.0 * s.up() + (rnd("belly", int(s.p[0]), int(s.p[1])) - 0.5) * 0.5) if s.f != "bottom" else None
        m.add("body", (ox + 3, 1, oz + bd), (bw - 6, 10, 2), belly)  # the round belly
        m.add("body", (ox + 5, 2.5, oz + bd + 2), (bw - 10, 7, 1), belly)
        m.add("body", (ox - 1, -1, oz - 1), (bw + 2, 5, bd + 2), coat(fur_ramp, (species, "skirt"), base=2.4, streak=1.6))


def boar(m):
    hide = coat("boar bristle", "boar", base=2.2, streak=1.2)
    ridge = lambda s: R("boar bristle", 0.8 + rnd("ridge", int(s.p[2])) * 0.8) if s.f == "top" and abs(s.p[0] - 8) < 2.5 else None
    belly = lambda s: R("boar bristle", 3.6) if s.f in ("+x", "-x", "+z", "-z") and s.p[1] < 2.5 else None
    m.add("body", (0, 0, 0), (16, 12, 24), over(hide, ridge, belly))
    eyes = lambda s: (eye("+z", 3.5, 8.5, 0.6, False)(s) or eye("+z", 12.5, 8.5, 0.6, False)(s))
    m.add("head", (0, 0, 0), (16, 12, 12), over(hide, eyes, ridge))
    nostrils = lambda s: R("boar snout", 0.5) if s.f == "+z" and abs(s.p[1] - 3.5) < 1 and abs(abs(s.p[0] - 8) - 1.5) < 0.6 else None
    m.add("head", (4, 1, 12), (8, 6, 4), over(coat("boar snout", "snout", base=3.2, streak=0.2), nostrils, lambda s: R("boar snout", 5.2) if s.f == "+z" else None))
    for x in (2, 13):
        m.add("head", (x, 2, 13), (1, 5, 1), coat("tusk", ("tusk", x), base=4.2, top=1.5, streak=0.2))
    for x in (1, 12):
        m.add("head", (x, 12, 2), (3, 3, 2), coat("boar bristle", ("ear", x), base=1.6, streak=0.3))
    for leg in ("leg_fl", "leg_fr", "leg_bl", "leg_br"):
        hoof = lambda s: R("eye", 1) if s.p[1] < 1.5 and s.f != "top" else None
        bristle = coat("boar bristle", leg, base=1.8, streak=0.6, h=8, rim=0.4)
        m.add(leg, (-0.5, 4, -0.5), (5, 4, 5), bristle)  # the upper leg over the knee at 4 px (ADR 0253)
        m.add("shin" + leg[3:], (0, 0, 0), (4, 5, 4), over(bristle, hoof))
    m.add("tail", (1, 1, 2), (2, 2, 6), coat("boar bristle", "tail", base=1.6, streak=0.4))
    m.add("tail", (1, 0, 0), (2, 3, 2), coat("boar bristle", "tuft", base=0.8, streak=0.4))


def deer(m):
    # a darker back than the other coats (lit less on top, a dark line along the spine), so the pale belly,
    # throat and rump stand out
    tan = coat("deer coat", "deer", base=2.4, top=0.8, streak=0.5)
    spine = lambda s: R("deer coat", 1.6 + (rnd("spine", int(s.p[2])) - 0.5) * 0.3) if s.f == "top" and abs(s.p[0] - 8) < 2.5 else None
    pale_belly = lambda s: R("deer pale", 4.5 + s.up()) if s.f == "bottom" or (s.f in ("+x", "-x") and s.p[1] < 2.5) else None
    rump = lambda s: R("deer pale", 5 + (rnd("rump", int(s.p[0]), int(s.p[1])) - 0.5)) if s.f == "-z" and (s.p[0] - 8) ** 2 / 42 + (s.p[1] - 6) ** 2 / 30 < 1 else None
    m.add("body", (0, 0, 0), (16, 12, 32), over(tan, rump, pale_belly, spine))
    throat = lambda s: R("deer pale", 4.6) if s.f == "+z" and 2 <= s.p[0] <= 6 else None
    m.add("neck", (0, 0, 0), (8, 12, 8), over(tan, throat))
    eyes = lambda s: (eye("+x", 5.5, 6.5, 0.8)(s) or eye("-x", 5.5, 6.5, 0.8)(s))
    nose = lambda s: R("eye", 1.2) if (s.f == "+z" and abs(s.p[0] - 4) < 1.6 and 4 < s.p[1] < 6.5) or (s.f == "top" and s.p[2] > 11 and abs(s.p[0] - 4) < 1.6) else None
    chin = lambda s: R("deer pale", 4.8) if s.f in ("+z", "bottom", "+x", "-x") and s.p[1] < 1.5 else None
    m.add("head", (0, 0, 0), (8, 8, 12), over(tan, eyes, nose, chin))
    m.add("head", (0, 8, 0), (8, 4, 5), tan)
    inner = lambda s: R("deer pale", 3.6) if s.f == "+z" else None
    for x in (-1, 7):
        m.add("head", (x, 10, 1), (2, 5, 1), over(coat("deer coat", ("ear", x), base=2.6, streak=0.2), inner))
    for leg in ("leg_fl", "leg_fr", "leg_bl", "leg_br"):
        lower = lambda s: R("deer coat", 1.6 + s.p[1] / 10) if s.p[1] < 9 and s.p[1] >= 1.5 and s.f != "top" else None
        hoof = lambda s: R("eye", 1) if s.p[1] < 1.5 else None
        m.add(leg, (-0.5, 10, -0.5), (5, 10, 5), tan)  # the upper leg over the knee at 10 px (ADR 0253)
        m.add("shin" + leg[3:], (0, 0, 0), (4, 11, 4), over(tan, hoof, lower))
    m.add("tail", (2, -1, 1), (4, 5, 2), over(coat("deer pale", "tail", base=5.0, streak=0.2), lambda s: R("deer coat", 3.6) if s.f in ("top", "-z") and s.p[1] > 2 else None))


def wolf(m):
    """On the deer's rig (ADR 0402): a deep chest and a narrow waist, a ruff round a low neck, a long muzzle, a hanging brush."""
    grey = coat("wolf coat", "wolf", base=2.6, top=1.0, streak=1.0)
    back = lambda s: R("wolf coat", 0.9 + rnd("back", int(s.p[0]), int(s.p[2])) * 1.2) if s.f == "top" else None
    pale = lambda s: R("wolf pale", 4.2 + rnd("pale", int(s.p[2])) * 0.8) if s.f == "bottom" or (s.f in ("+x", "-x", "+z") and s.q[1] < 2.5) else None
    m.add("body", (1, -2, 17), (14, 14, 14), over(grey, back, pale))
    m.add("body", (2.5, 0.5, 1), (11, 11, 17), over(grey, back, pale))
    m.add("neck", (-1.5, -1, -2), (11, 13, 9), over(coat("wolf coat", "ruff", base=3.4, top=0.6, streak=1.8), back, lambda s: R("wolf pale", 4.4) if s.f in ("+z", "bottom") else None))
    amber = lambda s: R("wolf eye", 5) if s.f == "+z" and 5 < s.p[1] < 7 and (1 < s.p[0] < 3 or 5 < s.p[0] < 7) else None
    cheek = lambda s: R("wolf pale", 4.4) if s.f in ("+x", "-x", "+z") and s.p[1] < 4 else None
    m.add("head", (-1, 1, 2), (10, 9, 8), over(grey, amber, cheek, back))
    nose = lambda s: R("eye", 0.6) if s.p[2] > 15 and s.p[1] > 4 else None
    mouth = lambda s: R("eye", 1.0) if s.f in ("+x", "-x") and 2.5 < s.p[1] < 3.5 else None
    m.add("head", (2, 1.5, 10), (4, 4, 7), over(coat("wolf pale", "muzzle", base=3.2, streak=0.3), nose, mouth))
    for x in (-0.5, 5.5):
        m.add("head", (x, 10, 3), (3, 4, 2), over(coat("wolf coat", ("ear", x), base=1.4, streak=0.3), lambda s: R("wolf pale", 3.0) if s.f == "+z" and s.q[1] < 3 else None))
    for leg in ("leg_fl", "leg_fr", "leg_bl", "leg_br"):
        fur = coat("wolf coat", leg, base=2.8, streak=0.6, h=20)
        m.add(leg, (-0.5, 9, -1), (5, 12, 6), fur)
        m.add("shin" + leg[3:], (0.5, 0, 0.5), (3, 10, 3), over(fur, lambda s: R("wolf pale", 3.6) if s.p[1] < 4 else None))
        m.add("shin" + leg[3:], (0.25, -0.25, 0.25), (4, 2, 5), coat("wolf pale", ("paw", leg), base=3.0, streak=0.2))
    brush = coat("wolf coat", "brush", base=2.2, streak=1.4)
    m.add("tail", (2, -3, 0), (4, 6, 4), brush)
    m.add("tail", (1.5, -11, -1), (5, 9, 4), over(brush, lambda s: R("wolf coat", 0.6) if s.p[1] < -8 else None))


def hare(m):
    fur = coat("hare fur", "hare", base=3.0, streak=0.8)
    belly = lambda s: R("hare pale", 4.6) if s.f == "bottom" or (s.f in ("+x", "-x", "+z") and s.p[1] < 2.5) else None
    m.add("body", (0, 0, 0), (8, 8, 12), over(fur, belly))
    eyes = lambda s: (eye("+x", 5.5, 5.5, 0.6)(s) or eye("-x", 5.5, 5.5, 0.6)(s))
    nose = lambda s: R("hare pink", 3.5) if s.f == "+z" and abs(s.p[0] - 4) < 1 and abs(s.p[1] - 3.5) < 0.6 else None
    muzzle = lambda s: R("hare pale", 5) if s.f == "+z" and s.p[1] < 3.5 and abs(s.p[0] - 4) < 2.5 else None
    m.add("head", (0, 0, 0), (8, 8, 8), over(fur, eyes, nose, muzzle))
    pink = lambda s: R("hare pink", 3.2 + 1.4 * s.up()) if s.f == "+z" and 0.8 < s.q[0] < s.size[0] - 0.8 and s.q[1] > 1 else None
    tip = lambda s: R("hare fur", 0.8) if s.q[1] > s.size[1] - 1.5 else None
    for x in (0.5, 4.5):
        m.add("ears", (x, 0, 1), (3, 11, 2), over(coat("hare fur", ("ear", x), base=3.2, streak=0.2), tip, pink))
    for leg in ("leg_fl", "leg_fr", "leg_bl", "leg_br"):
        m.add(leg, (0, 0, 0), (4, 4, 4), over(coat("hare fur", leg, base=2.4, streak=0.3), lambda s: R("hare pale", 4) if s.p[1] < 1 else None))
    m.add("tail", (2, 0, 1), (4, 4, 3), coat("hare pale", "tail", base=5.2, top=1.2, streak=0.3))


def snake(m):
    # each part's place along the body at rest (pixels from the tail's end), so the diamonds run on across parts
    along = {"head": 24, "neck": 16, "middle": 8, "tail": 0}

    def scales(part):
        def p(s):
            z = s.p[2] + along[part]
            n = (rnd("snake", part, s.f, int(s.p[0]), int(s.p[1]), int(s.p[2])) - 0.5) * 0.3
            if s.f == "bottom" or (s.f in ("+x", "-x") and s.p[1] < 1.5):
                return R("snake belly", 4.2 + ((int(z) % 2) * 0.6) + n)
            # one large dark blotch every 16 px along the back, edged a shade darker than the scales round it
            d = abs(s.p[0] - 4) * 1.4 + abs((z % 16) - 8) if s.f == "top" else 8 + abs((z % 16) - 8) - 2 * (s.p[1] - 1)
            if d < 5.0:
                return R("snake scale", 1.2 + n)
            if d < 6.0:
                return R("snake scale", 2.6 + n)
            return R("snake scale", (4.4 if s.f == "top" else 2.4 + 2 * s.up()) + n)
        return p
    eyes = lambda s: (eye("+x", 6.5, 5.5, 0.6)(s) or eye("-x", 6.5, 5.5, 0.6)(s))
    mouth = lambda s: R("snake scale", 0.4) if s.f == "+z" and abs(s.p[1] - 2.5) < 0.5 else None
    m.add("head", (0, 0, 0), (8, 7, 8), over(scales("head"), eyes, mouth))
    m.add("neck", (0.5, 0, 0), (7, 7, 8), scales("neck"))
    m.add("middle", (0.5, 0, 0), (7, 6, 8), scales("middle"))
    m.add("tail", (1, 0, 4), (6, 5, 4), scales("tail"))
    m.add("tail", (2, 0, 0), (4, 3, 4), scales("tail"))


def fish(m):
    """A perch-like fish: olive back with dark bars, a pale belly, reddish fins; head, body and tail a chain."""
    along = {"head": 16, "body": 8, "tail": 0}

    def scales(part):
        def p(s):
            z = s.p[2] + along[part]
            n = (rnd("fish", part, s.f, int(s.p[0]), int(s.p[1]), int(s.p[2])) - 0.5) * 0.3
            if s.f == "bottom" or (s.f in ("+x", "-x") and s.p[1] < 2.5):
                return R("fish belly", 4.4 + n)
            # dark bars down the flanks, one every 5 px along the body
            if s.f in ("+x", "-x", "top") and 4 < z < 19 and int(z) % 5 == 0 and s.p[1] > 3:
                return R("fish scale", 1.0 + n)
            return R("fish scale", (4.6 if s.f == "top" else 2.4 + 2 * s.up()) + n)
        return p
    fin = lambda s: R("fish fin", 3.0 + 1.5 * s.up() + (rnd("fin", s.f, int(s.p[1]), int(s.p[2])) - 0.5) * 0.4)
    eyes = lambda s: (eye("+x", 5.5, 4.5, 0.6)(s) or eye("-x", 5.5, 4.5, 0.6)(s))
    mouth = lambda s: R("fish scale", 0.6) if s.f == "+z" and abs(s.p[1] - 2.5) < 0.5 else None
    m.add("head", (1.5, 1, 0), (5, 6, 6), over(scales("head"), eyes, mouth))
    m.add("head", (2.5, 1.5, 6), (3, 4, 2), over(scales("head"), mouth))
    m.add("body", (1, 0, 0), (6, 8, 8), scales("body"))
    m.add("body", (4, 8, 1), (0, 3, 6), fin)
    m.add("body", (4, -1, 4), (0, 1, 3), fin)
    m.add("tail", (2, 1.5, 4), (4, 5, 4), scales("tail"))
    m.add("tail", (4, -1, -1), (0, 10, 5), fin)


def furnace(m):
    def stone(seed, soot=False):
        """Stone blocks in courses 6 px high, 10 long, offset a half each course, with lighter mortar; soot over the
        mouth on the front; the top lit."""
        def p(s):
            x, y, z = s.p
            along = x if s.f in ("+z", "-z", "top", "bottom") else z
            if s.f in ("top", "bottom"):
                row, col = int(z) // 6, (int(x) + (int(z) // 6) * 5) % 10
                edge = int(z) % 6 == 0 or col == 0
            else:
                row, col = int(y) // 6, (int(along) + (int(y) // 6) * 5) % 10
                edge = int(y) % 6 == 0 or col == 0
            n = (rnd(seed, s.f, int(x), int(y), int(z)) - 0.5) * 0.8 + (rnd(seed, "b", row, (int(along) + row * 5) // 10, s.f) - 0.5) * 1.4
            t = (5.0 if s.f == "top" else 1.2 if s.f == "bottom" else 2.4 + 1.6 * y / 20) + n
            if edge:
                t = 5.4 + n * 0.3
            if soot and s.f in ("-z",) and 6 <= x <= 26 and y >= 10:
                t -= 2.6 * max(0.0, 1 - abs(x - 16) / 11) * (1.2 - (y - 10) / 12)
            return R("hearth stone", t)
        return p
    def mouth(s):
        # the mouth's back, seen through the open door: embers low, glow above, soot black at its rim
        x, y = s.p[0], s.p[1]
        if s.f == "-z" and 8 <= x <= 24 and 4 <= y <= 16:
            if y < 8:
                return R("ember", 5 + (rnd("ember", int(x), int(y)) - 0.5) * 3)
            return R("ember", 3.2 - (y - 8) / 4 + (rnd("glow", int(x), int(y)) - 0.5))
        return None
    inner = lambda s: R("hearth stone", 0.3) if (s.f == "+x" and 7 <= s.p[0] <= 8 or s.f == "-x" and 24 <= s.p[0] <= 25 or s.f == "bottom" and s.p[1] >= 15 or s.f == "top" and s.p[1] <= 5) and s.p[2] < 4.5 else None
    m.add("body", (0, 0, 4), (32, 20, 28), over(stone("back"), mouth))
    m.add("body", (0, 0, 0), (32, 4, 4), over(stone("sill"), inner))
    m.add("body", (0, 16, 0), (32, 4, 4), over(stone("lintel", True), inner))
    m.add("body", (0, 4, 0), (8, 12, 4), over(stone("left", True), inner))
    m.add("body", (24, 4, 0), (8, 12, 4), over(stone("right", True), inner))
    m.add("body", (20, 20, 20), (8, 6, 8), over(coat("door copper", "chimney", base=2.6, streak=0.4), lambda s: R("eye", 0.3) if s.f == "top" and 1 < s.q[0] < 7 and 1 < s.q[2] < 7 else None))
    def door(s):
        x, y = s.q[0], s.q[1]
        if s.f == "-z" and 4 <= x <= 12 and 5 <= y <= 7:
            return R("eye", 0.6)  # the slot
        if s.f == "-z" and (x < 1.5 or x > 14.5 or y < 1.5 or y > 10.5):
            return R("door copper", 3.0 + (rnd("rivet", int(x), int(y)) < 0.25) * 2.5)
        return None
    m.add("door", (0, 0, 0), (16, 12, 4), over(coat("door copper", "door", base=3.6, streak=0.5), door))


def leaf(m):
    """The `leaves` effect's leaf (data/effects.toml): a flat broadleaf with a vein, lit toward its tip."""
    def p(s):
        x, z = s.p[0], s.p[2]
        dx, dz = (x - 6) / 6, (z - 4) / 4
        if dx * dx + dz * dz > 1:
            return None
        if abs(dz) < 0.2:
            return R("broadleaf leaves", 2.4)
        return R("broadleaf leaves", 3.6 + 1.8 * dx + (rnd("leaf", int(x), int(z)) - 0.5))
    m.add("leaf", (0, 2, 0), (12, 0, 8), p)


TORCH = """# A draft torch (Claude's, listed in data/drafts.txt): data/blocks.toml's `torch` (ADR 0117), a stick about 60 cm
# tall with a charred head bound in cord, standing in the middle of its cell; a wall's leans (crates/client models.rs).
colours = ["log"]
item = 0.6

[[part]]
name = "body"
box = [1, 1, 1]
voxels = "."

# the flame's place, on the head's top, and the state a placed one plays (ADR 0050): its small fire
[[point]]
name = "flame"
part = "body"
at = [4.0, 5.55, 4.0]

[[state]]
name = "placed"
effects = [{ effect = "torch flame", point = "flame" }]
"""


def handle(m, key):
    """A torch's handle: a stick 2 px across with its grain (streaks down each face, a knot or two), lit toward the
    head, a leather grip bound round its lower third and a cord collar under the head (the developer, 2026-12-01:
    "make the torch more pretty")."""
    def stick(s):
        if s.f == "bottom":
            return R("twig", 1)
        x = int(s.q[0] + s.q[2] + 0.5)
        y = s.p[1]
        grain = (rnd(key, "grain", s.f, x) - 0.5) * 1.6
        knot = -1.6 if rnd(key, "knot", s.f, x, int(y)) > 0.93 else 0
        return R("twig", 2.0 + 3.2 * s.up() + grain + knot + 0.6 * (x % 2) + (rnd(key, s.f, x, int(y)) - 0.5) * 0.5)
    m.add("body", (15, 0, 15), (2, 14, 2), stick)  # its top inside the collar, not flush with it

    def grip(s):
        if s.f in ("top", "bottom"):
            return R("leather", 2)
        y, x = s.q[1], s.q[0] + s.q[2]
        lap = (y * 2 + x * 0.7) % 2 < 0.35  # the strip's edge, wound on a slant
        return R("leather", (1.5 if lap else 3.6) + (rnd(key, "grip", s.f, int(x), int(y * 2)) - 0.5) * 0.8)
    m.add("body", (14.5, 2, 14.5), (3, 4, 3), grip)

    def collar(s):
        y = s.q[1]
        return R("cord", 2.2 if s.f == "bottom" else (5.0 if y > 1 else 3.4) + (rnd(key, "coll", s.f, int(s.q[0] + s.q[2])) - 0.5))
    m.add("body", (14.5, 13, 14.5), (3, 2, 3), collar)


def torch(m):
    """A torch (ADR 0117): the handle, a head of pitch-soaked cloth wound in slanting wraps, charred darker toward its
    top where embers glow through, and a crown of embers under the flame."""
    m.base = TORCH
    handle(m, "torch")

    def head(s):
        y, x = s.q[1], s.q[0] + s.q[2]
        if s.f == "bottom":
            return R("leather", 0.6)
        if s.f == "top":
            return R("ember", 3.5 + (rnd("coal", int(s.p[0]), int(s.p[2])) - 0.5) * 3)
        n = rnd("char", s.f, int(x), int(y))
        row = int(y)
        if row < 2:  # cloth wound on a slant, each turn's edge in shadow
            lap = (y + x * 0.5) % 2 < 0.6
            return R("leather", (1.2 if lap else 3.4 - row * 0.4) + (n - 0.5) * 0.8)
        if row == 2:
            return R("cord", 4.8 + (n - 0.5))  # the cord holding the wraps
        # charred cloth, its seams glowing more toward the top
        if n < (0.0, 0.0, 0.0, 0.1, 0.22, 0.38)[row]:
            return R("ember", 3.4 + row * 0.5 + n * 2)
        return R("eye", 1.6 - (row - 3) * 0.4 + (n - 0.5) * 1.0)
    m.add("body", (14, 15, 14), (4, 6, 4), head)

    def crown(s):
        if s.f == "bottom":
            return R("eye", 0)
        c = abs(s.p[0] - 16) + abs(s.p[2] - 16)
        return R("ember", 6.5 - 1.6 * c + (rnd("crown", s.f, int(s.p[0]), int(s.p[2]), int(s.q[1])) - 0.5) * 1.5) if s.f == "top" else R("ember", 2.5 + (rnd("crw", s.f, int(s.q[0] + s.q[2])) - 0.5) * 2)
    m.add("body", (14.5, 21, 14.5), (3, 1, 3), crown)


def coal_torch(m):
    """The coal torch (bug 2026-11-30_20-32-19): the torch's handle under a lump of coal bound in cord, a bit brighter;
    the coal black with a glint, its top a bed of embers."""
    m.base = TORCH.replace("A draft torch", "A draft coal torch").replace("torch` (ADR 0117)", "coal torch` (bug 2026-11-30_20-32-19)").replace("a charred head", "a coal lump for its head")
    handle(m, "coal torch")

    def head(s):
        y = s.q[1]
        if s.f == "top":
            return R("ember", 5 + (rnd("ccoal", int(s.p[0]), int(s.p[2])) - 0.5) * 3)
        if int(y) == 1:
            return R("cord", 4.4)  # the cord
        n = rnd("cchar", s.f, int(s.q[0] + s.q[2]), int(y))
        return R("ember", 3.5) if n > 0.9 and y > 3 else R("coal lump", 1.2 + (n - 0.5) * 1.6 + 0.5 * (y > 4))
    m.add("body", (14, 15, 14), (4, 6, 4), head)


def make():
    ramps()
    written, total = [], 0
    looks = [(f"ape {s} {c}", lambda m, s=s, c=c: look(m, s, f"ape fur {c}")) for s in SPECIES for c in COATS]
    for name, recipe in [("ape", ape), ("boar", boar), ("deer", deer), ("wolf", wolf), ("hare", hare), ("snake", snake), ("fish", fish), ("furnace", furnace), ("leaf", leaf), ("torch", torch), ("coal torch", coal_torch)] + looks:
        m = Figure(name)
        recipe(m)
        written += m.write()
        total += m.quads
    print(f"all figures: {total} quads")
    return written


if __name__ == "__main__":
    files = make()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
