"""The little pictures of the worlds on the map's Travel view: data/pictures/worlds/<body>.png and station.png.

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


def spots(rgb, p, seed, n, least, most, colour):
    """`n` round spots of a colour, most of them small."""
    r = np.random.default_rng(seed)
    for _ in range(n):
        c = r.normal(size=3)
        c /= np.linalg.norm(c)
        rgb[np.linalg.norm(p - c, axis=-1) < least + (most - least) * r.random() ** 3] = colour
    return rgb


def cracks(rgb, p, seed, n, wide, colour):
    """`n` great circles of a colour, wandering a little."""
    r = np.random.default_rng(seed)
    bend = noise(p * 3.0, seed) - 0.5
    for _ in range(n):
        a = r.normal(size=3)
        a /= np.linalg.norm(a)
        rgb[np.abs(p @ a + 0.35 * (r.random() - 0.5) + 0.25 * bend) < wide] = colour
    return rgb


def dot(p, x, y):
    """The point of the ball seen at (x, y)."""
    return np.array([x, y, np.sqrt(1 - x * x - y * y)])


def near(p, x, y):
    return np.linalg.norm(p - dot(p, x, y), axis=-1)


def io(p):
    rgb = steps(noise(p * 2.4, 3), [(0, [186, 132, 52]), (0.42, [222, 184, 78]), (0.52, [238, 214, 118]), (0.62, [244, 236, 190])])
    rgb = spots(rgb, p, 5, 26, 0.03, 0.12, [70, 48, 34])
    d = near(p, 0.3, -0.15)
    rgb[(d > 0.24) & (d < 0.34)] = [206, 84, 40]
    rgb[d < 0.08] = [48, 34, 30]
    return rgb


def europa(p):
    rgb = steps(noise(p * 1.5, 8), [(0, [176, 152, 128]), (0.45, [214, 202, 186]), (0.55, [234, 230, 222])])
    return cracks(rgb, p, 11, 16, 0.016, [150, 92, 62])


def ganymede(p):
    rgb = steps(noise(p * 1.3, 14), [(0, [92, 80, 72]), (0.47, [116, 104, 94]), (0.52, [168, 160, 150]), (0.62, [190, 184, 176])])
    return spots(rgb, p, 15, 22, 0.03, 0.1, [224, 222, 218])


def saturn():
    """The ball with its rings before and behind it."""
    def bands(p):
        q = tilt(p, 0.3)
        v = np.sin(q[..., 1] * 11.0) * 0.5 + 0.2 * np.sin(q[..., 1] * 29.0)
        return steps(v, [(-9, [196, 160, 106]), (-0.3, [220, 188, 132]), (0.1, [236, 212, 160]), (0.4, [246, 230, 190])])
    im = np.array(ball(bands, r=17.0))
    y, x = np.mgrid[0:N, 0:N]
    x, y = x - N / 2 + 0.5, -(y - N / 2 + 0.5)
    c, s = np.cos(0.3), np.sin(0.3)
    x, y = x * c + y * s, (y * c - x * s) * 3.4
    d = np.hypot(x, y)
    for inner, outer, colour in ((20.5, 23.5, [150, 128, 100]), (23.5, 27.5, [226, 200, 154]), (28.6, 31.4, [190, 166, 128])):
        ring = (d >= inner) & (d < outer) & ((im[..., 3] == 0) | (y < 0))
        im[ring] = [*colour, 255]
    return Image.fromarray(im, "RGBA")


def titan(p):
    q = tilt(p, 0.1)
    v = q[..., 1] * 0.35 + 0.5 * noise(q * np.array([1.2, 2.6, 1.2]), 17) + 0.25
    return steps(v, [(-9, [178, 108, 40]), (0.4, [208, 138, 54]), (0.52, [226, 162, 74]), (0.66, [214, 150, 80])])


def mimas(p):
    rgb = rocky([(0, [136, 136, 138]), (0.48, [166, 166, 168]), (0.58, [190, 190, 190])], 41, 2.0, 40, 0.05, 0.16, 0.16)(p)
    d = near(p, 0.32, 0.12)
    rgb[d < 0.42] = [204, 204, 204]
    rgb[d < 0.35] = [108, 108, 112]
    rgb[d < 0.09] = [220, 220, 220]
    return rgb


def enceladus(p):
    rgb = steps(noise(p * 2.0, 43), [(0, [204, 220, 232]), (0.45, [226, 236, 242]), (0.55, [244, 248, 250])])
    for k in range(4):
        rgb[(np.abs(p[..., 0] * 0.9 + p[..., 1] * 0.35 + 0.42 - 0.17 * k + 0.05 * noise(p * 6, 4)) < 0.022) & (p[..., 1] < -0.45)] = [92, 168, 206]
    return cracks(rgb, p, 44, 4, 0.012, [170, 198, 216])


def cracked(stops, seed, n, wide, colour, holes=26):
    def ground(p):
        return cracks(rocky(stops, seed, 1.8, holes, 0.05, 0.18, 0.12)(p), p, seed, n, wide, colour)
    return ground


def iapetus(p):
    rgb = steps(noise(p * 2.2, 51), [(0, [186, 180, 170]), (0.5, [216, 212, 204])])
    rgb[p[..., 0] + 0.35 * (noise(p * 3.0, 52) - 0.5) < 0.05] = [62, 46, 36]
    rgb[np.abs(p[..., 1]) < 0.025] = [120, 100, 84]
    return rgb


def smooth_ball(low, mid, high, spot=None):
    def ground(p):
        q = tilt(p, 0.5)
        rgb = steps(q[..., 1] + 0.06 * noise(q * np.array([2.0, 8.0, 2.0]), 61), [(-9, low), (-0.35, mid), (0.45, high)])
        if spot is not None:
            rgb[((q[..., 0] - 0.2) / 0.22) ** 2 + ((q[..., 1] + 0.2) / 0.1) ** 2 < 1.0] = spot
            rgb[((q[..., 0] - 0.24) / 0.2) ** 2 + ((q[..., 1] + 0.33) / 0.03) ** 2 < 1.0] = [236, 244, 255]
        return rgb
    return ground


def miranda(p):
    rgb = rocky([(0, [120, 120, 124]), (0.5, [150, 150, 154]), (0.6, [172, 172, 176])], 71, 2.2, 24, 0.05, 0.14, 0.14)(p)
    for x, y, r in ((-0.35, 0.25, 0.42), (0.45, -0.3, 0.36)):
        d = near(p, x, y)
        rgb[d < r] = [96, 96, 102]
        rgb[(d < r) & (np.sin(d * 48.0) > 0.25)] = [206, 208, 212]
    return rgb


def triton(p):
    rgb = steps(noise(p * 6.0, 81), [(0, [140, 150, 146]), (0.48, [170, 178, 170]), (0.58, [196, 200, 190])])
    cap = p[..., 1] + 0.3 * (noise(p * 3.0, 82) - 0.5) < -0.1
    rgb[cap] = [236, 204, 192]
    r = np.random.default_rng(83)
    for _ in range(9):
        x, y = r.uniform(-0.6, 0.5), r.uniform(-0.8, -0.3)
        d = p[..., :2] - np.array([x, y])
        rgb[cap & (d[..., 0] > 0) & (d[..., 0] < 0.2) & (np.abs(d[..., 1] - 0.4 * d[..., 0]) < 0.02 + 0.08 * d[..., 0])] = [96, 78, 74]
    return rgb


def pluto(p):
    rgb = rocky([(0, [150, 122, 100]), (0.45, [186, 160, 136]), (0.56, [208, 188, 166])], 91, 1.8, 18, 0.05, 0.14, 0.1)(p)
    edge = 0.16 * (noise(p * 4.0, 92) - 0.5)
    rgb[(np.abs(p[..., 1] + 0.32 + edge) < 0.15) & (p[..., 0] < -0.12)] = [96, 54, 40]
    # the heart: two lobes and the point under them
    x, y = p[..., 0] - 0.2, p[..., 1] + 0.05
    left = (x + 0.17) ** 2 / 0.05 + (y - 0.08) ** 2 / 0.09 < 1
    right = (x - 0.22) ** 2 / 0.06 + (y - 0.1) ** 2 / 0.07 < 1
    foot = (y < 0.05) & (y > -0.42) & (np.abs(x + 0.02) < 0.42 * (y + 0.42) / 0.47)
    rgb[right | foot] = [226, 212, 196]
    rgb[left] = [246, 238, 224]
    return rgb


def charon(p):
    rgb = rocky([(0, [118, 116, 114]), (0.46, [146, 143, 140]), (0.57, [168, 165, 161])], 95, 1.9, 22, 0.05, 0.14, 0.12)(p)
    rgb[p[..., 1] + 0.12 * noise(p * 5.0, 96) > 0.8] = [126, 78, 62]
    rgb[np.abs(p[..., 1] - 0.05 - 0.2 * (noise(p * 3.0, 97) - 0.5)) < 0.035] = [84, 82, 84]
    return rgb


def ceres(p):
    rgb = rocky([(0, [70, 68, 66]), (0.46, [92, 90, 88]), (0.57, [112, 110, 108])], 99, 2.0, 34, 0.05, 0.18, 0.14)(p)
    d = near(p, 0.15, 0.3)
    rgb[d < 0.17] = [122, 124, 128]
    rgb[(d < 0.05) | (near(p, 0.23, 0.31) < 0.025)] = [255, 255, 250]
    return spots(rgb, p, 98, 12, 0.015, 0.03, [214, 214, 208])


def lump(ground, wide, high, seed, r=27.0):
    """A moon that is not round: a ball squeezed, its edge knobbly."""
    y, x = np.mgrid[0:N, 0:N]
    x, y = (x - N / 2 + 0.5) / r / wide, -(y - N / 2 + 0.5) / r / high
    turn = np.arctan2(y, x)
    edge = 1 + 0.07 * np.sin(2 * turn + seed) + 0.05 * np.sin(3 * turn + 2.1 * seed) + 0.03 * np.sin(5 * turn + 0.7 * seed)
    x, y = x / edge, y / edge
    s = x * x + y * y
    p = np.stack([x, y, np.sqrt(np.clip(1 - s, 0, 1))], -1)
    lit = p @ (np.array((-0.55, 0.6, 0.6)) / np.linalg.norm((-0.55, 0.6, 0.6)))
    check = ((np.mgrid[0:N, 0:N].sum(0) % 2) - 0.5) * 0.08
    shade = steps(lit + check, [(-9, [0.16] * 3), (-0.12, [0.34] * 3), (0.12, [0.58] * 3), (0.34, [0.8] * 3), (0.6, [1.0] * 3), (0.92, [1.1] * 3)])
    return save_rgba(ground(p) * shade, s <= 1.0)


def phobos(p):
    rgb = rocky([(0, [92, 80, 72]), (0.48, [116, 102, 92]), (0.58, [136, 122, 110])], 101, 2.2, 34, 0.05, 0.2, 0.16)(p)
    d = near(p, -0.5, 0.05)
    for k in range(6):
        rgb[(np.abs(p[..., 1] - 0.45 + 0.17 * k) < 0.018) & (d > 0.5)] = [76, 66, 60]
    rgb[d < 0.44] = [150, 150, 154]
    rgb[d < 0.36] = [80, 72, 66]
    return rgb


def dull(low, mid, high, seed, n=26):
    return rocky([(0, low), (0.47, mid), (0.58, high)], seed, 2.0, n, 0.06, 0.24, 0.15)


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
    "Io": lambda: ball(io, r=26),
    "Europa": lambda: ball(europa, r=25),
    "Ganymede": lambda: ball(ganymede, r=27.5),
    "Amalthea": lambda: lump(dull([120, 50, 34], [156, 68, 44], [184, 92, 58], 111), 1.0, 0.66, 1.0, 25),
    "Saturn": saturn,
    "Mimas": lambda: ball(mimas, r=20),
    "Enceladus": lambda: ball(enceladus, r=21),
    "Tethys": lambda: ball(cracked([(0, [180, 182, 186]), (0.5, [206, 208, 210]), (0.6, [226, 226, 226])], 113, 1, 0.05, [140, 144, 150], 34), r=22),
    "Dione": lambda: ball(cracked([(0, [150, 150, 152]), (0.5, [180, 180, 180]), (0.6, [202, 200, 198])], 115, 7, 0.018, [240, 244, 248]), r=22.5),
    "Rhea": lambda: ball(rocky([(0, [146, 142, 136]), (0.46, [174, 170, 164]), (0.57, [198, 194, 188])], 117, 1.8, 50, 0.04, 0.2, 0.14), r=24),
    "Titan": lambda: ball(titan, r=27.5, rim=[236, 178, 104]),
    "Iapetus": lambda: ball(iapetus, r=23.5),
    "Hyperion": lambda: lump(dull([84, 66, 52], [150, 122, 98], [178, 150, 124], 119, 70), 1.0, 0.72, 2.0, 24),
    "Phoebe": lambda: lump(dull([52, 48, 46], [72, 67, 64], [94, 88, 84], 121, 40), 1.0, 0.94, 3.0, 20),
    "Uranus": lambda: ball(smooth_ball([140, 206, 214], [160, 220, 226], [188, 234, 236]), r=30, rim=[214, 244, 246]),
    "Miranda": lambda: ball(miranda, r=20),
    "Ariel": lambda: ball(cracked([(0, [160, 160, 162]), (0.5, [186, 186, 186]), (0.6, [208, 208, 206])], 123, 6, 0.028, [226, 226, 222]), r=23),
    "Umbriel": lambda: ball(dull([68, 66, 68], [86, 84, 86], [106, 104, 104], 125, 44), r=23),
    "Titania": lambda: ball(cracked([(0, [126, 118, 112]), (0.5, [152, 144, 138]), (0.6, [174, 166, 160])], 127, 2, 0.03, [214, 210, 204]), r=24.5),
    "Oberon": lambda: ball(lambda p: spots(dull([110, 96, 90], [136, 122, 114], [158, 144, 136], 129, 30)(p), p, 131, 9, 0.03, 0.09, [54, 44, 42]), r=24.5),
    "Puck": lambda: lump(dull([72, 70, 72], [92, 90, 92], [112, 110, 112], 133), 1.0, 0.96, 4.0, 18),
    "Neptune": lambda: ball(smooth_ball([44, 84, 184], [58, 108, 208], [84, 138, 228], spot=[30, 56, 140]), r=30, rim=[130, 180, 255]),
    "Triton": lambda: ball(triton, r=26),
    "Proteus": lambda: lump(dull([66, 64, 62], [88, 86, 84], [110, 107, 104], 135, 32), 1.0, 0.92, 5.0, 21),
    "Nereid": lambda: lump(dull([122, 122, 126], [148, 148, 152], [172, 172, 176], 137, 20), 1.0, 0.86, 6.0, 18),
    "Pluto": lambda: ball(pluto, r=25),
    "Charon": lambda: ball(charon, r=23),
    "Ceres": lambda: ball(ceres, r=22),
    "Phobos": lambda: lump(phobos, 1.0, 0.78, 1.3, 23),
    "Deimos": lambda: lump(dull([124, 106, 92], [152, 134, 118], [178, 160, 144], 139, 5), 1.0, 0.8, 5.4, 19),
    "station": station,
}

if __name__ == "__main__":
    for name, make in PICTURES.items():
        make().save(f"{OUT}{name}.png")
