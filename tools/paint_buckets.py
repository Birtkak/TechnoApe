"""Paint the bucket hollow, with its water a real volume at four fills: a quarter, half, three quarters and full.

    python -I tools/paint_buckets.py

The water stands in the bucket's mouth at its level, so a part-filled bucket shows real water lying lower inside
rather than a painted disc (bugs/2026-12-06_14-06-07: "half full buckets just should hold less water that moves a
bit around inside ... it just looks like there is material inside the bucket that dissapears when u fill it more").
The mouth is open (the rim is a ring, not a lid) and the inner faces are dark copper, so a bucket reads as deep.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import paint_clutter as pc  # noqa: E402


def bucket(name, fill, note, ramp="copper nugget", colours="copper", liquid="water"):
    m = pc.Model(name)
    copper = pc.metal((name, "body"), None, ramp=ramp)

    def inside(face, x, y, w, h):
        """A wall's inner face: dark copper, the light let in at the mouth, the bottom in shadow."""
        n = (pc.rnd(name, "inside", face, x, y) - 0.5) * 0.4
        return pc.R(ramp, 0.35 + 1.0 * (1 - y / max(1, h - 1)) + n)

    def floor(face, x, y, w, h):
        """The cavity's floor: darkest in its middle, a little light at its edges."""
        dx, dy = abs(x + 0.5 - w / 2) / (w / 2), abs(y + 0.5 - h / 2) / (h / 2)
        n = (pc.rnd(name, "floor", x, y) - 0.5) * 0.3
        return pc.R(ramp, 0.25 + 0.65 * max(dx, dy) + n)

    def rim_inside(face, x, y, w, h):
        """The rim's inner edge: dark, catching a little light."""
        return pc.R(ramp, 1.5 + (pc.rnd(name, "rim", x, y) - 0.5) * 0.5)

    # the bucket's walls: a bottom and four thin sides, so the mouth is open and the water inside is seen;
    # their inner faces are dark, so the bucket reads as deep rather than as a solid block
    m.box((10, 0, 12), (12, 2, 10), copper, sides={"top": floor})
    m.box((10, 2, 12), (2, 11, 10), pc.metal((name, "wall x-"), None, ramp=ramp), sides={"+x": inside})
    m.box((20, 2, 12), (2, 11, 10), pc.metal((name, "wall x+"), None, ramp=ramp), sides={"-x": inside})
    m.box((12, 2, 12), (8, 11, 2), pc.metal((name, "wall z-"), None, ramp=ramp), sides={"+z": inside})
    m.box((12, 2, 20), (8, 11, 2), pc.metal((name, "wall z+"), None, ramp=ramp), sides={"-z": inside})
    # the rim: a ring of four bars round the mouth (a solid slab would lid the bucket), its inner faces dark
    rim = pc.metal((name, "rim"), "y+", ramp=ramp)
    for at, size, side in [((9, 13, 11), (3, 1, 12), "+x"), ((20, 13, 11), (3, 1, 12), "-x"), ((12, 13, 11), (8, 1, 3), "+z"), ((12, 13, 20), (8, 1, 3), "-z")]:
        m.box(at, size, rim, sides={side: rim_inside})
    # the water: a box in the mouth, as high as the bucket is full (none in the empty one)
    if fill > 0:
        h = max(1, int(round(10 * fill)))
        water = pc.metal((name, "water"), None, ramp=liquid)
        m.box((12, 2, 14), (8, h, 6), pc.topped(water, lambda face, x, y, w, hh: pc.R(liquid, 4.2 + 0.6 * ((x + y) % 3 == 0))))
        wet = len(m.boxes) - 1
    # the handle over the mouth
    for k, (at, size) in enumerate([((9, 14, 16.5), (1, 6, 1)), ((22, 14, 16.5), (1, 6, 1)), ((10, 19, 16.5), (12, 1, 1))]):
        m.box(at, size, pc.metal((name, "handle", k), None, ramp=ramp))
    files = m.write(colours, note, item=0.6)
    if fill > 0:
        # the water in a part of its own, "water": the game tilts it as the hand moves (client models.rs `sloshed`)
        toml, sep = pc.OUT / f"{name}.toml", "\n\n[[part.boxes]]\n"
        head, *boxes = toml.read_text(encoding="utf-8").rstrip("\n").split(sep)
        water = boxes.pop(wet)
        part = '\n\n[[part]]\nname = "water"\nparent = "body"\nat = [0, 0, 0]\nbox = [1, 1, 1]\nvoxels = "."'
        toml.write_text(sep.join([head, *boxes]) + part + sep + water + "\n", encoding="utf-8")
    return files


if __name__ == "__main__":
    written = []
    written += bucket("bucket", 0.0, "a beaten copper bucket")
    written += bucket("water bucket", 1.0, "a beaten copper bucket, full of water")
    for band, fill in ((1, 0.3), (2, 0.55), (3, 0.8)):
        written += bucket(f"water bucket {band}", fill, f"a beaten copper bucket, {fill:.0%} of water")
    # the steel bucket ([draft]): the copper one's shape in steel plate; any fluid in it is drawn as its water
    steel = dict(ramp="steel", colours="hematite")
    written += bucket("steel bucket", 0.0, "a steel bucket beaten from plate", **steel)
    written += bucket("steel bucket of water", 1.0, "a steel bucket, full", **steel)
    for band, fill in ((1, 0.3), (2, 0.55), (3, 0.8)):
        written += bucket(f"steel bucket of water {band}", fill, f"a steel bucket, {fill:.0%} full", **steel)
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in written if f not in have]) + "\n", encoding="utf-8")
    print(len(written), "files")
