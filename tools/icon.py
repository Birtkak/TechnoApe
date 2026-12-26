"""The game's icon: an ape in a space helmet with the logo's orbit round it, painted as pixels.

`python3 tools/icon.py` writes data/icon/icon.ico (the exe's, crates/client/build.rs) and data/icon/icon-32.png and
icon-256.png (the window's and the taskbar's, crates/client/src/icon.rs); `python3 tools/icon.py <file.png>` also a sheet of every
size on a dark and a light ground, to look at. Small sizes are painted on their own grid with fewer details, not shrunk.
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

RIM, RIM_LIT, RIM_DARK, EDGE = (205, 216, 228), (246, 250, 255), (128, 146, 170), (16, 26, 44)
GLASS, GLASS_LIT = (18, 44, 78), (38, 84, 130)
FUR, FUR_LIT, FUR_DARK = (104, 66, 40), (136, 90, 56), (70, 43, 27)
SKIN, SKIN_LIT, SKIN_DARK = (222, 172, 126), (242, 200, 156), (178, 126, 88)
INK, WHITE = (30, 18, 14), (255, 255, 255)
RING, RING_DARK, MOON = (112, 212, 255), (52, 138, 196), (255, 214, 92)

FACES = {
    16: [(1, 6, 1, 2), (0, 12, 1, 1), (1, 11, 1, 1)],
    20: [(1, 7, 2, 2), (0, 15, 1, 1), (1, 14, 1, 1)],
    24: [(1, 9, 2, 2), (0, 15, 1, 1), (1, 14, 1, 1)],
    32: [(1, 12, 2, 3), (1, 17, 1, 1), (0, 20, 2, 1), (2, 19, 1, 1)],
}


def paint(n):
    """The icon on an n x n grid of dots, RGBA."""
    small, tiny = n < 40, n < 24
    m = n * OVER
    v = (np.arange(m) + 0.5) / m * 2 - 1
    x, y = np.meshgrid(v, v)
    img = np.zeros((m, m, 4), np.uint8)
    dot = 2 / n

    def put(where, colour):
        img[where] = (*colour, 255)

    def oval(cx, cy, rx, ry):
        return ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1

    def pair(cx, cy, rx, ry):
        return oval(-cx, cy, rx, ry) | oval(cx, cy, rx, ry)

    # the orbit: its back half first, the front half over the helmet
    tilt, cy, a, b = -0.30, 0.34, 0.99, 0.27
    rx = x * np.cos(tilt) + (y - cy) * np.sin(tilt)
    ry = -x * np.sin(tilt) + (y - cy) * np.cos(tilt)
    # (as many dots thick everywhere: the distance from the ellipse by its gradient)
    f = (rx / a) ** 2 + (ry / b) ** 2 - 1
    far = np.abs(f) / (2 * np.sqrt((rx / a**2) ** 2 + (ry / b**2) ** 2) + 1e-9)
    ring = far < max(0.034, dot * 0.55)
    if not tiny:
        put(ring & (ry <= 0), RING_DARK)

    # the helmet: a dark edge, the rim lit from the upper right, the glass
    hy, r = (0.0, 1.0) if tiny else (-0.10, 0.84)
    if not tiny:
        put(oval(0, hy, r, r), EDGE)
        r -= max(0.035, dot * 0.7)
    put(oval(0, hy, r, r), RIM)
    put(oval(0, hy, r, r) & ~oval(0.10, hy - 0.10, r, r), RIM_DARK)
    put(oval(0, hy, r, r) & ~oval(-0.07, hy + 0.07, r, r), RIM_LIT)
    g = r - (0.13 if tiny else 0.11 if small else 0.10)
    put(oval(0, hy, g, g), GLASS)

    glass = oval(0, hy, g, g)
    # the ape: ears, fur, the face's two eye rounds and the muzzle
    fy = 0.0
    if tiny:
        x, y = x / 1.28, y / 1.28  # (the face larger in the helmet: `oval` and `pair` measure by these)
    ears = pair(0.50, fy - 0.06, 0.15, 0.19)
    put(ears & glass, SKIN_DARK)
    if not small:
        put(pair(0.50, fy - 0.06, 0.085, 0.12) & glass, SKIN)
    head = (oval(0, fy - 0.10, 0.47, 0.50) | oval(0, fy + 0.22, 0.45, 0.36)) & glass
    put(head, FUR)
    put(head & ~oval(0.07, fy + 0.02, 0.50, 0.62), FUR_DARK)
    put(head & ~oval(-0.08, fy + 0.06, 0.48, 0.60) & (y < 0.1), FUR_LIT)
    put(pair(0.17, fy - 0.12, 0.21, 0.21), SKIN)
    muzzle = oval(0, fy + 0.22, 0.36, 0.27) & glass
    put(muzzle, SKIN)
    if not small:
        put(muzzle & ~oval(0, fy + 0.15, 0.38, 0.26), SKIN_DARK)
    put(oval(0, fy + 0.13, 0.24 if not tiny else 0.2, 0.11), SKIN_LIT)
    # the brow, the eyes with a glint, the nose and the smile
    if not small:
        put(pair(0.17, fy - 0.27, 0.17, 0.055), FUR_DARK)
        put(pair(0.17, fy - 0.10, 0.085, 0.115), INK)
        put(oval(-0.14, fy - 0.14, 0.035, 0.04) | oval(0.20, fy - 0.14, 0.035, 0.04), WHITE)
        put(pair(0.065, fy + 0.13, 0.035, 0.035), INK)
    smile = oval(0, fy + 0.22, 0.24, 0.15) & ~oval(0, fy + 0.22 - max(0.05, dot * 0.9), 0.26, 0.15) & (y > fy + 0.24)
    if not small:
        put(smile, INK)

    # a gleam on the glass, up at the left, off the face
    if not small:
        gleam = glass & ~oval(0.09, hy + 0.09, g, g) & (y < -0.32) & (x < -0.2)
        put(gleam, GLASS_LIT)
    if tiny:
        # (the orbit alone would hide the chin: a short bright collar)
        x, y = x * 1.28, y * 1.28
        put(oval(0, hy, r, r) & (y > 0.76), RING)
    else:
        put(ring & (ry > 0), RING)
        mx, my = -0.80, 0.66
        put(oval(mx, my, 0.13, 0.13), EDGE)
        put(oval(mx, my, 0.095, 0.095), MOON)

    # each dot the colour most of its samples have
    keys = (img[..., 3].astype(np.uint32) << 24) | (img[..., 0].astype(np.uint32) << 16) | (img[..., 1].astype(np.uint32) << 8) | img[..., 2]
    cells = keys.reshape(n, OVER, n, OVER).swapaxes(1, 2).reshape(n * n, -1)
    out = np.zeros((n * n, 4), np.uint8)
    for k, c in enumerate(cells):
        vals, count = np.unique(c, return_counts=True)
        w = int(vals[count.argmax()])
        out[k] = (w >> 16 & 255, w >> 8 & 255, w & 255, w >> 24)
    out = out.reshape(n, n, 4)
    # a small face's eyes, nose and smile are set dot by dot, or rounding tears them: (x from the middle, y, width, height)
    for dx, top, w, h in FACES.get(n, []):
        for left in (n // 2 + dx, n // 2 - dx - w):
            out[top : top + h, left : left + w] = (*INK, 255)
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
