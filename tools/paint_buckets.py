"""Paint the water bucket at four fills, so the held bucket shows how full it is: the full one, and three with the
water lying lower in the mouth (a ring of the inner wall above it).

    python -I out/paint_buckets.py
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import paint_clutter as pc  # noqa: E402


def mouth_filled(ramp, t, rim_ramp, rim_t, fill, wall_ramp="copper nugget"):
    """A box's top as an open mouth: a rim one pixel wide, the water filling the middle `fill` of it (a square
    about its centre), and the inner wall between them where it is not full."""

    def p(face, x, y, w, h):
        if min(x, y, w - 1 - x, h - 1 - y) == 0:
            return pc.R(rim_ramp, rim_t)
        # the water's square: `fill` of the inner box, about its middle
        inner_w, inner_h = max(1, w - 2), max(1, h - 2)
        half_w, half_h = max(0, int(round(inner_w * fill / 2))), max(0, int(round(inner_h * fill / 2)))
        cx, cy = (w - 1) / 2, (h - 1) / 2
        if abs(x - cx) <= half_w and abs(y - cy) <= half_h:
            return pc.R(ramp, t + (0.8 if (x + y) % 5 == 0 else 0))
        return pc.R(wall_ramp, 2.2 + (0.5 if (x + y) % 4 == 0 else 0))

    return p


def bucket(name, fill, note):
    inside = mouth_filled("water", 4.5, "copper nugget", 6.5, fill)
    m = pc.Model(name)
    m.box((10, 0, 12), (12, 12, 10), pc.topped(pc.metal((name, "body"), None), inside))
    # the rim sits on the body, not level with its top: two tops on one plane flickered (bug 2026-11-29_15-14-24)
    m.box((9, 12, 11), (14, 1, 12), pc.topped(pc.metal((name, "rim"), "y+"), inside))
    for k, (at, size) in enumerate([((9, 13, 16.5), (1, 6, 1)), ((22, 13, 16.5), (1, 6, 1)), ((10, 18, 16.5), (12, 1, 1))]):
        m.box(at, size, pc.metal((name, "handle", k), None))
    return m.write("copper", note, item=0.6)


if __name__ == "__main__":
    written = []
    written += bucket("water bucket", 1.0, "a beaten copper bucket, full of water")
    for band, fill in ((1, 0.3), (2, 0.55), (3, 0.8)):
        written += bucket(f"water bucket {band}", fill, f"a beaten copper bucket, {fill:.0%} of water")
    print(len(written), "files")
