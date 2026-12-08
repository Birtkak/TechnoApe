"""Paint the berry bush and the wild wheat as voxel models, as the reeds are (the developer, 2026-12-07: "put the berry
bush and wheat back but as a 3d model like the cat tails").

    python -I tools/paint_bush_wheat.py

Writes data/models/berry bush.* and wild wheat.*; both are plant rows of data/clutter.toml.
"""
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402


def leaves(seed, ragged=False):
    """Foliage in clumps three pixels wide, lit at the top; `ragged`: a plane's round, broken outline."""
    def p(face, x, y, w, h):
        up = 1.0 if face == "top" else 0.0 if face == "bottom" else 1.0 - y / max(1, h - 1)
        if ragged:
            dx, dy = (x + 0.5) / w * 2 - 1, (y + 0.5) / h * 2 - 1
            if dx * dx + dy * dy > 0.95 - 0.5 * pc.rnd(seed, x // 2, y // 2, "edge"):
                return None
        clump = pc.rnd(seed, face, x // 3, y // 3)
        return pc.R("berry bush", 1.0 + 2.6 * up + 2.4 * clump + (pc.rnd(seed, face, x, y) - 0.5))
    return p


def berry(face, x, y, w, h):
    """A red berry, two pixels across, its upper corner glinting."""
    if face == "bottom":
        return pc.R("berry", 2)
    return pc.R("berry", 6.5 if (x, y) == (0, 0) else 4 if y == 0 else 3)


def berry_bush():
    m = pc.Model("berry bush", w=128)
    m.box((15, 0, 15), (2, 7, 2), pc.rock("twig", "bush stem"))
    # the crown: a heart and four lobes of other heights, so no side is a flat wall
    m.box((8, 5, 8), (16, 15, 16), leaves("heart"))
    for k, (at, size) in enumerate([((4, 4, 11), (6, 11, 11)), ((22, 6, 9), (6, 10, 12)), ((10, 3, 4), (12, 11, 6)), ((9, 7, 22), (12, 10, 6)), ((11, 19, 10), (10, 4, 11))]):
        m.box(at, size, leaves(("lobe", k)))
    # leaves past the boxes' edges
    m.box((1, 2, 16), (30, 25, 0), leaves("sprig a", True), (0, 45, 0))
    m.box((1, 2, 16), (30, 25, 0), leaves("sprig b", True), (0, -45, 0))
    # the berries stand out of the leaves on every side
    for at in [(3, 11, 14), (3, 7, 19), (27, 12, 12), (27, 9, 18), (13, 10, 3), (19, 6, 3), (12, 13, 27), (18, 10, 27),
               (9, 17, 7), (23, 17, 23), (14, 22, 13), (18, 22, 18)]:
        m.box(at, (2, 2, 2), berry, share="berry")
    return m.write("grass", "a crown of leafy lobes, ragged sprigs, red berries standing out")


def stalk(face, x, y, w, h):
    """Green at the root, straw above."""
    up = 1.0 - y / max(1, h - 1)
    return pc.R("fern", 3 + 2 * up) if up < 0.25 and face == "side" else pc.R("straw", 2.5 + 2.5 * up)


def ear(seed):
    """Grains two pixels tall in two rows half a grain apart, a soft shade under each."""
    def p(face, x, y, w, h):
        if face != "side":
            return pc.R("straw", 6 if face == "top" else 2)
        return pc.R("straw", (4 if (y + x) % 2 else 5.5) + (pc.rnd(seed, face, x, y) - 0.5))
    return p


def blades(seed):
    """A crossed plane of thin dry stalks and leaves between the real ones, some with a small ear."""
    stems = [(3 + 4 * k + int(3 * pc.rnd(seed, k)), 17 + int(14 * pc.rnd(seed, k, "h")), pc.rnd(seed, k, "lean") * 6 - 3) for k in range(6)]

    def p(face, x, y, w, h):
        up = h - 1 - y
        for sx, tall, lean in stems:
            at = round(sx + lean * (up / tall) ** 2)
            if up <= tall and (x == at or up > tall - 6 and x == at + (up % 2)):
                return pc.R("fern", 3.5) if up < 5 else pc.R("straw", 2.5 + 3 * up / tall)
        return None
    return p


def wild_wheat():
    m = pc.Model("wild wheat", w=128)
    for k, (x, z, h, tx, tz) in enumerate([(8, 10, 25, 5, 6), (17, 7, 29, 6, -3), (23, 16, 24, -3, -7), (12, 20, 28, -5, 4), (19, 23, 22, -7, -4)]):
        m.box((x, 0, z), (1, h, 1), stalk, (tx, 0, tz))
        # (a box turns about its middle, so the ear's middle is set along the stalk's lean)
        far = h / 2 + 3
        dx, dz = -far * math.sin(math.radians(tz)), far * math.sin(math.radians(tx))
        m.box((round(x - 0.5 + dx, 2), h / 2 + far - 4, round(z - 0.5 + dz, 2)), (2, 7, 2), ear(("ear", k)), (tx, 0, tz))
    m.box((1, 0, 16), (30, 32, 0), blades("wheat a"), (0, 30, 0))
    m.box((1, 0, 16), (30, 32, 0), blades("wheat b"), (0, 120, 0))
    return m.write("grass", "five stalks with their ears, dry blades between them")


if __name__ == "__main__":
    written = berry_bush() + wild_wheat()
    for f in written[::2]:
        toml = pc.ROOT / f
        toml.write_text(toml.read_text(encoding="utf-8").replace("tools/paint_clutter.py", "tools/paint_bush_wheat.py"), encoding="utf-8")
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in written if f not in have]) + "\n", encoding="utf-8")
    print(written)
