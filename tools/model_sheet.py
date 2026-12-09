#!/usr/bin/env python3
"""A contact sheet of painted-box models, to read without the game:

    python -I tools/model_sheet.py out/sheet.png "copper pick" flint ...
    python -I tools/model_sheet.py --3q out/sheet.png "wooden fence" brazier ...

Plain: each model's boxes drawn back to front by their +z face only, at 8 screen pixels a model pixel, on grass green.
shortcut: no turn, no side or top faces; a model with turned boxes shows them unturned. `--3q`: seen from its front
(-z, the side its placer stood on), a little from the side and above, every face pixel by pixel with the box turns
(`engine::models` Bx::pixel_quads), lit by face, the cell's outline drawn; models taller than a block fit their tile.
The game's own shot is the real check (`run=stand model=name`)."""
import math
import sys
import tomllib
from pathlib import Path

from PIL import Image, ImageDraw

MODELS = Path(__file__).resolve().parent.parent / "data" / "models"
S, CELL = 8, 32


def front(name):
    row = tomllib.loads((MODELS / f"{name}.toml").read_text(encoding="utf-8"))
    png = Image.open(MODELS / f"{name}.png").convert("RGBA")
    out = Image.new("RGBA", (CELL * S, CELL * S), (86, 125, 70, 255))
    boxes = [b for p in row["part"] for b in p.get("boxes", [])]
    for b in sorted(boxes, key=lambda b: b["at"][2] + b["size"][2]):
        (x, y, _), (sx, sy, sz), (u, v) = b["at"], b["size"], b["uv"]
        if sx == 0 or sy == 0:
            continue
        face = png.crop((u + sz, v + sz, u + sz + sx, v + sz + sy)).resize((sx * S, sy * S), Image.NEAREST)
        out.alpha_composite(face, (round(x * S), round((CELL - y - sy) * S)))
    ImageDraw.Draw(out).text((4, 2), name, fill=(255, 255, 255, 255))
    return out


def _rot(turn):
    """Z * Y * X, degrees, as the game turns a box about its middle."""
    ax, ay, az = (math.radians(t) for t in turn)
    cx, sx, cy, sy, cz, sz = math.cos(ax), math.sin(ax), math.cos(ay), math.sin(ay), math.cos(az), math.sin(az)
    X = ((1, 0, 0), (0, cx, -sx), (0, sx, cx))
    Y = ((cy, 0, sy), (0, 1, 0), (-sy, 0, cy))
    Z = ((cz, -sz, 0), (sz, cz, 0), (0, 0, 1))
    mul = lambda a, b: tuple(tuple(sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)) for i in range(3))  # noqa: E731
    return mul(Z, mul(Y, X))


def _app(m, v):
    return tuple(sum(m[i][k] * v[k] for k in range(3)) for i in range(3))


YAW, PITCH, TILE = math.radians(-30), math.radians(28), 384


def three_q(name):
    row = tomllib.loads((MODELS / f"{name}.toml").read_text(encoding="utf-8"))
    png = Image.open(MODELS / f"{name}.png").convert("RGBA")
    # the camera: in front (-z), turned toward +x, above; right = f x up, as the game's
    cam = (math.sin(-YAW) * math.cos(PITCH), math.sin(PITCH), -math.cos(YAW) * math.cos(PITCH))
    f = tuple(-c for c in cam)
    r = (f[1] * 0 - f[2] * 1, f[2] * 0 - f[0] * 0, f[0] * 1 - f[1] * 0)
    n = math.sqrt(sum(c * c for c in r))
    r = tuple(c / n for c in r)
    u = (r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0])
    dot = lambda a, b: a[0] * b[0] + a[1] * b[1] + a[2] * b[2]  # noqa: E731
    light = {0: 0.80, 1: 0.62, 2: 1.0, 3: 0.45, 4: 0.55, 5: 0.88}
    quads = []
    for part in row["part"]:
        for b in part.get("boxes", []):
            sx, sy, sz = b["size"]
            s = (sx, sy, sz)
            m = _rot(b.get("turn", [0, 0, 0]))
            mid = tuple(b["at"][i] + s[i] / 2 for i in range(3))
            bu, bv = b["uv"]
            rects = [(bu + sz + sx, bv + sz, sz, sy), (bu, bv + sz, sz, sy), (bu + sz, bv, sx, sz), (bu + sz + sx, bv, sx, sz), (bu + sz, bv + sz, sx, sy), (bu + 2 * sz + sx, bv + sz, sx, sy)]
            faces = [((sx, sy, sz), (0, 0, -sz), (0, -sy, 0)), ((0, sy, 0), (0, 0, sz), (0, -sy, 0)), ((0, sy, 0), (sx, 0, 0), (0, 0, sz)),
                     ((0, 0, sz), (sx, 0, 0), (0, 0, -sz)), ((0, sy, sz), (sx, 0, 0), (0, -sy, 0)), ((sx, sy, 0), (-sx, 0, 0), (0, -sy, 0))]
            normals = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
            thin = [a for a in range(3) if s[a] == 0]
            for k, (o, eu, ev) in enumerate(faces):
                if thin and k // 2 != thin[0]:
                    continue
                nrm = _app(m, normals[k])
                if not thin and dot(nrm, cam) <= 0:
                    continue
                rx, ry, rw, rh = rects[k & ~1] if thin else rects[k]
                world = lambda p: tuple(mid[i] + _app(m, tuple(p[j] - s[j] / 2 for j in range(3)))[i] for i in range(3))  # noqa: E731
                for v in range(rh):
                    for q in range(rw):
                        c = png.getpixel((rx + q, ry + v)) if rx + q < png.width and ry + v < png.height else (0, 0, 0, 0)
                        if c[3] == 0:
                            continue
                        pts = []
                        for du, dv in ((0, 0), (1, 0), (1, 1), (0, 1)):
                            p = tuple(o[i] + eu[i] * (q + du) / rw + ev[i] * (v + dv) / rh for i in range(3))
                            pts.append(world(p))
                        cen = tuple(sum(p[i] for p in pts) / 4 for i in range(3))
                        sh = light[k] if not thin else 0.85
                        quads.append((dot(cen, f), [(dot(p, r), -dot(p, u)) for p in pts], tuple(min(255, int(ch * sh)) for ch in c[:3])))
    out = Image.new("RGBA", (TILE, TILE), (74, 82, 92, 255))
    d = ImageDraw.Draw(out)
    # fit: the cell and every quad
    corners = [(x, y, z) for x in (0, 32) for y in (0, 32) for z in (0, 32)]
    pts = [(dot(p, r), -dot(p, u)) for p in corners] + [p for _, ps, _ in quads for p in ps]
    x0, x1 = min(p[0] for p in pts), max(p[0] for p in pts)
    y0, y1 = min(p[1] for p in pts), max(p[1] for p in pts)
    sc = (TILE - 40) / max(x1 - x0, y1 - y0, 48)
    ox, oy = (TILE - (x1 - x0) * sc) / 2 - x0 * sc, (TILE - (y1 - y0) * sc) / 2 - y0 * sc + 8
    to = lambda p: (ox + p[0] * sc, oy + p[1] * sc)  # noqa: E731
    floor = [(0, 0, 0), (32, 0, 0), (32, 0, 32), (0, 0, 32)]
    d.polygon([to((dot(p, r), -dot(p, u))) for p in floor], fill=(96, 120, 80, 255))
    for a, b in [(0, 1), (1, 3), (3, 2), (2, 0), (4, 5), (5, 7), (7, 6), (6, 4), (0, 4), (1, 5), (2, 6), (3, 7)]:
        d.line([to((dot(corners[a], r), -dot(corners[a], u))), to((dot(corners[b], r), -dot(corners[b], u)))], fill=(120, 130, 140, 255))
    for _, ps, c in sorted(quads, key=lambda q: -q[0]):
        d.polygon([to(p) for p in ps], fill=c + (255,), outline=c + (255,))
    d.text((6, 4), name, fill=(255, 255, 255, 255))
    return out


if __name__ == "__main__":
    args = sys.argv[1:]
    q = args[0] == "--3q"
    if q:
        args = args[1:]
    names, draw, size = args[1:], (three_q if q else front), (TILE if q else CELL * S)
    cols = min(6, len(names))
    sheet = Image.new("RGBA", (cols * size, -(-len(names) // cols) * size))
    for k, n in enumerate(names):
        sheet.paste(draw(n), (k % cols * size, k // cols * size))
    sheet.save(args[0])
    print(args[0])
