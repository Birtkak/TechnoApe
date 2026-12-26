"""The game's icon: the planet with a moon's orbit from the logo on the title screen (`hud::planet`), painted as pixels.

`python3 tools/icon.py` writes data/icon/icon.ico (the exe's, crates/client/build.rs) and data/icon/icon-32.png and
icon-256.png (the window's and the taskbar's, crates/client/src/icon.rs); `python3 tools/icon.py <file.png>` also a sheet of every
size on a dark and a light ground, to look at. Small sizes are painted on their own grid, not shrunk.
Needs Pillow and numpy.
"""
import io
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "data" / "icon"
# each size: the grid it is painted on, and how many pixels a dot takes
SIZES = {16: (16, 1), 20: (20, 1), 24: (24, 1), 32: (32, 1), 40: (40, 1), 48: (48, 1), 64: (64, 1), 128: (64, 2), 256: (64, 4)}
OVER = 8  # samples a dot, each way; a dot takes the colour most of them have

# the colours of `hud::planet`
DARK, LIT, ORBIT, MOON = (18, 51, 92), (51, 140, 199), (112, 212, 255), (245, 250, 255)
EDGE = (10, 20, 38)


def paint(n):
    """The icon on an n x n grid of dots, RGBA: `hud::planet`, its measures in the planet's radius."""
    # the smallest have a larger planet and a tighter orbit, or the orbit is all that fits
    r, a, b, thick = (0.68, 1.42, 0.40, 0.0) if n <= 24 else (0.62, 1.58, 0.42, 0.0) if n <= 40 else (0.57, 1.75, 0.42, 0.055)
    m, dot = n * OVER, 2 / n / r
    v = ((np.arange(m) + 0.5) / m * 2 - 1) / r
    x, y = np.meshgrid(v, v)
    disc = x**2 + y**2 <= 1
    lit = disc & ((x - 0.35) ** 2 + (y + 0.35) ** 2 <= 0.8)
    tilt = -0.35
    u, w = x * np.cos(tilt) + y * np.sin(tilt), -x * np.sin(tilt) + y * np.cos(tilt)
    # (as thick all round: the distance from the ellipse by its gradient)
    far = np.abs((u / a) ** 2 + (w / b) ** 2 - 1) / (2 * np.sqrt((u / a**2) ** 2 + (w / b**2) ** 2) + 1e-9)
    orbit = far < max(thick, dot * 0.62)
    mx, my, side = -0.83 * a, 0.49 * a, max(0.19, dot)
    moon = np.maximum(np.abs(x - np.round(mx / dot) * dot), np.abs(y - np.round(my / dot) * dot)) <= side

    img = np.zeros((m, m, 4), np.uint8)
    for where, colour in ((orbit & (w <= 0), ORBIT), (disc, DARK), (lit, LIT), (orbit & (w > 0), ORBIT), (moon, MOON)):
        img[where] = (*colour, 255)

    # each dot the colour most of its samples have
    keys = (img[..., 3].astype(np.uint32) << 24) | (img[..., 0].astype(np.uint32) << 16) | (img[..., 1].astype(np.uint32) << 8) | img[..., 2]
    cells = keys.reshape(n, OVER, n, OVER).swapaxes(1, 2).reshape(n * n, -1)
    out = np.zeros((n * n, 4), np.uint8)
    for k, c in enumerate(cells):
        vals, count = np.unique(c, return_counts=True)
        p = int(vals[count.argmax()])
        out[k] = (p >> 16 & 255, p >> 8 & 255, p & 255, p >> 24)
    out = out.reshape(n, n, 4)
    # a dark edge a dot wide, so the moon and the orbit show on a light ground too
    if n > 24:
        full = np.pad(out[..., 3] > 0, 1)
        near = full[:-2, 1:-1] | full[2:, 1:-1] | full[1:-1, :-2] | full[1:-1, 2:]
        out[near & (out[..., 3] == 0)] = (*EDGE, 255)
    return Image.fromarray(out, "RGBA")


def ico(pictures):
    """An .ico of the pictures: plain bitmaps up to 128 (every reader takes them), the 256 a PNG as Windows wants it."""
    head, body, at = struct.pack("<3H", 0, 1, len(pictures)), b"", 6 + 16 * len(pictures)
    for im in pictures:
        n = im.width
        if n >= 256:
            f = io.BytesIO()
            im.save(f, "PNG")
            data = f.getvalue()
        else:
            px = np.asarray(im)[::-1]
            mask = np.packbits(px[..., 3] == 0, axis=1)
            mask = np.pad(mask, ((0, 0), (0, -mask.shape[1] % 4)))
            data = struct.pack("<3I2H6I", 40, n, 2 * n, 1, 32, 0, 0, 0, 0, 0, 0) + px[..., [2, 1, 0, 3]].tobytes() + mask.tobytes()
        head += struct.pack("<4B2H2I", n % 256, n % 256, 0, 0, 1, 32, len(data), at + len(body))
        body += data
    return head + body


def main():
    made = {}
    for size, (n, k) in SIZES.items():
        made[size] = paint(n).resize((n * k, n * k), Image.NEAREST)
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "icon.ico").write_bytes(ico(list(made.values())))
    for size in (32, 256):
        made[size].save(OUT / f"icon-{size}.png")
    if len(sys.argv) > 1:
        sheet = Image.new("RGB", (900, 620), (24, 28, 36))
        sheet.paste((240, 242, 245), (0, 310, 900, 620))
        for top in (20, 330):
            at = 20
            for size in reversed(SIZES):
                sheet.paste(made[size], (at, top), made[size])
                at += size + 16
        sheet.save(sys.argv[1])


if __name__ == "__main__":
    main()
