"""The little pictures of the worlds on a ship's "Where to?" screen: data/pictures/worlds/<body>.png and station.png.

64 x 64 pixels, a ball lit from the upper left in a few flat steps of colour, its ground from noise on the ball itself.
Run from the repo's root: python3 tools/world-pictures.py
"""
import numpy as np
from PIL import Image

N = 64
OUT = "data/pictures/worlds/"


def noise(p, seed, octaves=5, gain=0.5):
    """Fractal value noise at the points p (.., 3), about 0 to 1."""
    out, amp, total = 0.0, 1.0, 0.0
    for o in range(octaves):
        q = p * 2.0**o + seed * 17.3 + 100.0
        c = np.floor(q).astype(np.int64)
        f = q - c
        f = f * f * (3 - 2 * f)
        v = 0.0
        for k in range(8):
            d = np.array([k & 1, k >> 1 & 1, k >> 2 & 1])
            h = (c + d) @ np.array([374761393, 668265263, 2147483647]) + seed * 1274126177 + o * 971
            h = (h ^ (h >> 13)) * 1274126177 & 0xFFFFFFFF
            h = (h ^ (h >> 16)) & 0xFFFF
            v = v + h / 65535.0 * np.prod(np.where(d == 1, f, 1 - f), axis=-1)
        out, total, amp = out + amp * v, total + amp, amp * gain
    return out / total


def steps(v, stops):
    """Flat colours: the last of `stops` (from, rgb) that v reaches."""
    rgb = np.zeros(v.shape + (3,))
    for at, c in stops:
        rgb[v >= at] = c
    return rgb


def craters(p, seed, n, least, most):
    """How deep the ground at p lies in `n` round craters: -1 in a floor, 1 on a rim lit from the upper left, 0 outside."""
    r = np.random.default_rng(seed)
    out = np.zeros(p.shape[:-1])
    for _ in range(n):
        c = r.normal(size=3)
        c /= np.linalg.norm(c)
        c[2] = abs(c[2])
        size = least + (most - least) * r.random() ** 3
        d = np.linalg.norm(p - c, axis=-1) / size
        side = ((p - c) @ np.array([-0.6, 0.7, 0.2])) / size
        out = np.where(d < 0.75, np.where(side > 0.3, -1.6, -0.7), np.where(d < 1.0, np.where(side < 0, 1.0, 0.2), out))
    return out


def ball(ground, r=30.0, light=(-0.55, 0.6, 0.6), rim=None):
    y, x = np.mgrid[0:N, 0:N]
    x, y = (x - N / 2 + 0.5) / r, -(y - N / 2 + 0.5) / r
    s = x * x + y * y
    on = s <= 1.0
    p = np.stack([x, y, np.sqrt(np.clip(1 - s, 0, 1))], -1)
    lit = p @ (np.array(light) / np.linalg.norm(light))
    # (checkered between two steps, as pixel painters do it)
    check = ((np.mgrid[0:N, 0:N].sum(0) % 2) - 0.5) * 0.08
    shade = steps(lit + check, [(-9, [0.16] * 3), (-0.12, [0.34] * 3), (0.12, [0.58] * 3), (0.34, [0.8] * 3), (0.6, [1.0] * 3), (0.92, [1.1] * 3)])
    rgb = ground(p) * shade
    if rim is not None:
        edge = (s > 0.9) & (lit > 0.0)
        rgb[edge] = rgb[edge] * 0.45 + np.array(rim) * 0.55
    return save_rgba(rgb, on)


def save_rgba(rgb, on):
    a = np.where(on, 255, 0)[..., None]
    return Image.fromarray(np.concatenate([np.clip(rgb, 0, 255) * (a > 0), a], -1).astype(np.uint8), "RGBA")


def tilt(p, a):
    c, s = np.cos(a), np.sin(a)
    return np.stack([p[..., 0] * c - p[..., 1] * s, p[..., 0] * s + p[..., 1] * c, p[..., 2]], -1)


def terra(p):
    h = noise(p * 1.7, 6)
    rgb = steps(h, [(0, [24, 62, 130]), (0.42, [36, 92, 168]), (0.49, [58, 132, 190]), (0.515, [206, 190, 130]), (0.53, [84, 146, 62]), (0.6, [56, 112, 48]), (0.67, [128, 118, 92])])
    rgb[np.abs(p[..., 1]) + 0.12 * noise(p * 5, 3) > 0.96] = [236, 244, 250]
    cloud = noise(p * np.array([2.2, 4.5, 2.2]), 11)
    rgb[cloud > 0.6] = [240, 245, 250]
    return rgb


def rocky(stops, seed, scale, n, least, most, bump):
    def ground(p):
        rgb = steps(noise(p * scale, seed), stops)
        return rgb * (1 + bump * craters(p, seed + 1, n, least, most))[..., None]
    return ground


def mars(p):
    rgb = rocky([(0, [118, 52, 34]), (0.42, [160, 74, 42]), (0.5, [192, 96, 54]), (0.6, [214, 128, 78])], 4, 1.8, 14, 0.06, 0.2, 0.14)(p)
    rgb[p[..., 1] + 0.1 * noise(p * 6, 2) > 0.95] = [244, 236, 230]
    return rgb


def jupiter(p):
    q = tilt(p, 0.12)
    wave = q[..., 1] + 0.05 * (noise(q * np.array([3.0, 9.0, 3.0]), 5) - 0.5)
    bands = np.sin(wave * 15.0) * 0.5 + 0.25 * np.sin(wave * 37.0 + 1.0)
    rgb = steps(bands, [(-9, [150, 98, 66]), (-0.35, [190, 138, 96]), (0.0, [216, 178, 134]), (0.3, [236, 214, 178])])
    spot = ((q[..., 0] - 0.3) / 0.24) ** 2 + ((q[..., 1] + 0.32) / 0.13) ** 2
    rgb[spot < 1.0] = [196, 84, 54]
    rgb[spot < 0.35] = [222, 116, 78]
    return rgb


def venus(p):
    q = tilt(p, -0.25)
    v = noise(q * np.array([1.4, 4.2, 1.4]) + 0.5 * noise(q * 2.0, 8)[..., None], 9)
    return steps(v, [(0, [186, 138, 74]), (0.42, [212, 168, 96]), (0.5, [232, 198, 130]), (0.6, [246, 224, 170])])


def callisto(p):
    rgb = rocky([(0, [62, 54, 48]), (0.45, [82, 72, 62]), (0.56, [104, 92, 80])], 12, 2.4, 0, 0.1, 0.1, 0.0)(p)
    r = np.random.default_rng(3)
    for _ in range(60):
        c = r.normal(size=3)
        c /= np.linalg.norm(c)
        rgb[np.linalg.norm(p - c, axis=-1) < 0.03 + 0.06 * r.random() ** 3] = [178, 170, 158]
    return rgb


def station():
    """The station from above: hull, wings of panels, tunnel to the left, as crates/server/src/station.rs builds it."""
    im = np.zeros((N, N, 4), np.uint8)

    def box(x, y, w, h, c):
        im[y : y + h, x : x + w] = [*c, 255]

    for top in (3, 39):
        box(31, top - (0 if top < 32 else 4), 3, 26, [120, 128, 140])
        for row in range(4):
            for col in (20, 35):
                box(col, top + row * 5 + (row > 1), 10, 4, [34, 58, 128])
                box(col, top + row * 5 + (row > 1), 10, 1, [70, 108, 190])
                box(col + 4, top + row * 5 + (row > 1), 1, 4, [92, 132, 208])
    box(18, 26, 28, 12, [226, 232, 238])
    box(18, 26, 28, 2, [250, 252, 255])
    box(18, 35, 28, 3, [168, 178, 190])
    box(28, 30, 6, 3, [96, 180, 230])
    box(39, 30, 3, 3, [96, 180, 230])
    box(11, 29, 7, 6, [206, 212, 220])
    box(8, 26, 3, 12, [96, 102, 112])
    box(8, 31, 3, 2, [110, 200, 255])
    return Image.fromarray(im, "RGBA")


grey = [(0, [92, 92, 96]), (0.44, [132, 132, 134]), (0.52, [164, 164, 162]), (0.6, [188, 188, 184])]
brown = [(0, [98, 86, 76]), (0.45, [128, 114, 100]), (0.54, [152, 138, 122]), (0.62, [174, 160, 142])]
PICTURES = {
    "Terra": lambda: ball(terra, rim=[130, 190, 255]),
    "Luna": lambda: ball(rocky(grey, 21, 1.6, 26, 0.06, 0.26, 0.13), r=26),
    "Mars": lambda: ball(mars, r=28, rim=[240, 170, 130]),
    "Jupiter": lambda: ball(jupiter, r=31.5),
    "Callisto": lambda: ball(callisto, r=26),
    "Venus": lambda: ball(venus, rim=[255, 240, 200]),
    "Mercury": lambda: ball(rocky(brown, 33, 2.2, 40, 0.05, 0.2, 0.15), r=25),
    "station": station,
}

if __name__ == "__main__":
    for name, make in PICTURES.items():
        make().save(f"{OUT}{name}.png")
