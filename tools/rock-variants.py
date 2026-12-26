"""Takes the 1 m grid out of a ground's painting: `python3 tools/rock-variants.py "<texture>"...` (its three paintings side by side, data/textures).

A block picks one of three paintings by its place. They must meet each other at the edges, and most were painted from one drawing, so the
same dark patch lay at the same spot of every block and a cliff showed rows of it. Each painting keeps its edge here, and gets as its middle
its own drawing moved by some way (a painting tiles with itself), another way in each. The cut between the two winds along where they
are most alike, so no seam shows. No colour is added. It does little for layered rock (limestone's sides). Run it once a texture: a second run cuts what is cut.
"""
import random
import sys
import zlib
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
N = 32
WAYS = 128
# how deep the cut may lie from the edge, in pixels
DEEP = 7


def spots():
    """The pixel at each way round and depth: (WAYS, DEEP, 2)."""
    a = np.arange(WAYS) / WAYS * 2 * np.pi
    d = np.stack([np.cos(a), np.sin(a)], 1)
    r = (N / 2 - 0.5) / np.abs(d).max(1)
    at = (N / 2 - 0.5) + d[:, None] * (r[:, None] - 1 - np.arange(DEEP)[None])[..., None]
    return np.clip(np.rint(at), 0, N - 1).astype(int)


SPOTS = spots()


def cut(diff):
    """The cheapest closed way round through `diff`, a depth for each way: (its cost a step, the depths)."""
    cost = diff[SPOTS[..., 1], SPOTS[..., 0]] + 1.0
    best = (np.inf, None)
    for first in range(DEEP):
        s = np.full(DEEP, np.inf)
        s[first] = cost[0, first]
        back = []
        for w in range(1, WAYS):
            p = np.pad(s, 1, constant_values=np.inf)
            three = np.stack([p[:-2], p[1:-1], p[2:]])
            k = three.argmin(0)
            back.append(k - 1)
            s = three.min(0) + cost[w]
        ends = [d for d in (first - 1, first, first + 1) if 0 <= d < DEEP]
        d = min(ends, key=lambda e: s[e])
        if s[d] < best[0]:
            way = [d]
            for k in reversed(back):
                way.append(way[-1] + k[way[-1]])
            best = (s[d], way[::-1])
    return best[0] / WAYS, np.array(best[1])


def inside(depth):
    """The pixels within the cut."""
    y, x = np.mgrid[0:N, 0:N] - (N / 2 - 0.5)
    way = np.rint(np.arctan2(y, x) / (2 * np.pi) * WAYS).astype(int) % WAYS
    return N / 2 - 0.5 - np.maximum(np.abs(x), np.abs(y)) > depth[way] + 1


def grey(a):
    return a[..., :3] @ [0.3, 0.59, 0.11]


def soft(g):
    """What the eye sees of it from some way off."""
    f = np.fft.rfft2(g) * np.exp(-(np.fft.fftfreq(N)[:, None] ** 2 + np.fft.rfftfreq(N)[None] ** 2) * 60)
    return np.fft.irfft2(f, (N, N))


def shows(all3):
    """How plainly the metre shows: what the three have in common, against an even grey."""
    return soft(np.mean([grey(a) for a in all3], 0)).std()


def vary(three, seed):
    rnd, best = random.Random(seed), None
    # (many moves tried for each, the few with the least seam kept, then the three that have the least in common)
    kept = []
    for a in three:
        tries = []
        for _ in range(60):
            dx, dy = rnd.randrange(N), rnd.randrange(N)
            if min(dx, N - dx) + min(dy, N - dy) < 9:
                continue
            b = np.roll(a, (dy, dx), (0, 1))
            c, way = cut(np.abs(a[..., :3].astype(float) - b[..., :3]).sum(2))
            tries.append((c, len(tries), np.where(inside(way)[..., None], b, a)))
        kept.append([t[2] for t in sorted(tries, key=lambda t: t[:2])[:12]])
    for a in kept[0]:
        for b in kept[1]:
            for c in kept[2]:
                s = shows((a, b, c))
                if best is None or s < best[0]:
                    best = (s, (a, b, c))
    return best


if __name__ == "__main__":
    for name in sys.argv[1:]:
        path = ROOT / f"data/textures/{name}.png"
        im = Image.open(path)
        a = np.asarray(im.convert("RGBA"))
        if a.shape != (N, 3 * N, 4):
            sys.exit(f"{name}: not three paintings of {N} x {N}")
        three = [a[:, k * N:(k + 1) * N] for k in range(3)]
        after, new = vary(three, zlib.crc32(name.encode()))
        Image.fromarray(np.concatenate(new, 1)).convert(im.mode).save(path)
        print(f"{name}: {shows(three):.1f} -> {after:.1f}")
