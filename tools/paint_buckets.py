"""Paint the bucket hollow, with its water a real volume at four fills: a quarter, half, three quarters and full.

    python -I out/paint_buckets.py

The water stands in the bucket's mouth at its level, so a part-filled bucket shows real water lying lower inside
rather than a painted disc (bugs/2026-12-06_14-06-07: "half full buckets just should hold less water that moves a
bit around inside ... it just looks like there is material inside the bucket that dissapears when u fill it more").
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import paint_clutter as pc  # noqa: E402


def bucket(name, fill, note):
    m = pc.Model(name)
    copper = pc.metal((name, "body"), None)
    # the bucket's walls: a bottom and four thin sides, so the mouth is open and the water inside is seen
    m.box((10, 0, 12), (12, 2, 10), copper)
    m.box((10, 2, 12), (2, 11, 10), pc.metal((name, "wall x-"), None))
    m.box((20, 2, 12), (2, 11, 10), pc.metal((name, "wall x+"), None))
    m.box((12, 2, 12), (8, 11, 2), pc.metal((name, "wall z-"), None))
    m.box((12, 2, 20), (8, 11, 2), pc.metal((name, "wall z+"), None))
    # the water: a box in the mouth, as high as the bucket is full
    h = max(1, int(round(10 * fill)))
    water = pc.metal((name, "water"), None, ramp="water")
    m.box((12, 2, 14), (8, h, 6), pc.topped(water, lambda face, x, y, w, hh: pc.R("water", 4.2 + 0.6 * ((x + y) % 3 == 0))))
    # the rim and the handle over the mouth
    m.box((9, 13, 11), (14, 1, 12), pc.metal((name, "rim"), "y+"))
    for k, (at, size) in enumerate([((9, 14, 16.5), (1, 6, 1)), ((22, 14, 16.5), (1, 6, 1)), ((10, 19, 16.5), (12, 1, 1))]):
        m.box(at, size, pc.metal((name, "handle", k), None))
    return m.write("copper", note, item=0.6)


if __name__ == "__main__":
    written = []
    written += bucket("bucket", 0.0, "a beaten copper bucket")
    written += bucket("water bucket", 1.0, "a beaten copper bucket, full of water")
    for band, fill in ((1, 0.3), (2, 0.55), (3, 0.8)):
        written += bucket(f"water bucket {band}", fill, f"a beaten copper bucket, {fill:.0%} of water")
    print(len(written), "files")
