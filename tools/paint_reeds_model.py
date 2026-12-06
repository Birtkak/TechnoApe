"""Paint the reeds as a voxel model with a painted clump: four real stalks with joints and cattail heads, and two
crossed painted planes of a dense clump between them (bugs/2026-12-06_14-06-25: "reeds still ugly and flat looking").

    python -I tools/paint_reeds_model.py

Writes data/models/reeds.toml and its painting; the clutter row `reeds` (data/clutter.toml) is a plant, and
`clutter::Still::load` draws a plant from its model when it has one.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402


def stalk(seed, dry=False):
    """A reed's stalk: dark at the root, lit at the top, a joint every seven pixels, a lit edge down one side."""
    ramp = "dead leaf" if dry else "fern"

    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.9
        if face == "top":
            return pc.R(ramp, 4.0)
        if face == "bottom":
            return pc.R(ramp, 1.2)
        t = 2.6 + 2.2 * (1.0 - y / max(1, h - 1)) + n
        if y % 7 == 0:
            t -= 1.4  # a joint
        if x == w - 1:
            t += 0.9  # the edge the light catches
        return pc.R(ramp, t)

    return p


def head(seed):
    """A cattail: a dark brown spindle, its edge darker still."""
    def p(face, x, y, w, h):
        n = (pc.rnd(seed, face, x, y) - 0.5) * 0.7
        if min(x, y, w - 1 - x, h - 1 - y) == 0:
            return pc.R("twig", 1.4 + n)
        return pc.R("twig", 3.0 + 1.4 * (1.0 - y / max(1, h - 1)) + n)
    return p


def clump(seed):
    """A crossed plane's painting: six or seven stalks of a clump, thin leaves arching out, cattail heads on the
    taller ones, all on a transparent ground (a texel with no colour stays empty)."""
    stalks = [(4, 36), (9, 42), (15, 31), (21, 39), (26, 34)]
    tips = {}

    def p(face, x, y, w, h):
        # y counts down from the face's top edge: the ground is h - 1
        for sx, tall in stalks:
            if x != sx:
                continue
            top = h - tall
            if y < top:
                continue
            # the head over the last seven pixels
            if y - top < 7 and tall >= 36:
                if min(y - top, 6 - (y - top)) == 0:
                    return pc.R("twig", 1.6)
                return pc.R("twig", 3.0 + 1.4 * (1.0 - (y - top) / 6.0))
            t = 2.6 + 2.2 * (1.0 - (y - top) / max(1, tall - 1))
            if (y - top) % 9 == 0:
                t -= 1.4  # a joint
            if x == sx:
                t += 0.45
            return pc.R("fern", t)
        # leaves: a few thin blades leaning out of the base, one pixel wide
        for k, (from_x, to_x, height) in enumerate([(2, 8, 22), (30, 24, 20), (14, 6, 16), (19, 27, 18)]):
            t = (h - 1 - y) / max(1, height)
            if 0.0 <= t <= 1.0:
                x_at = from_x + (to_x - from_x) * t * t
                if abs(x - x_at) < 0.8:
                    return pc.R("fern", 3.0 + 1.8 * t)
        return None

    return p


def make():
    m = pc.Model("reeds", w=256)
    # four real stalks in the cell, leaning a little, two of them dry
    for k, (x, z, h, lean, dry) in enumerate([(7, 9, 30, 4.0, False), (18, 12, 38, -3.0, False), (12, 22, 26, 3.5, True), (23, 21, 34, -4.0, False)]):
        top = 8 + h
        m.box((x, 0, z), (2, top, 2), stalk(("reeds", k), dry), (lean, 0, lean * 0.6))
        if h >= 26 and k != 2:
            m.box((x, top, z), (2, 6, 2), head(("head", k)), (lean, 0, lean * 0.6))
    # the clump: two crossed painted planes between the stalks
    m.box((1, 0, 14), (30, 42, 0), clump("a"))
    m.box((14, 0, 1), (0, 42, 30), clump("b"))
    return m.write("grass", "four stalks of reed and two crossed clumps, heads and leaves")


if __name__ == "__main__":
    files = make()
    toml = pc.OUT / "reeds.toml"
    text = toml.read_text(encoding="utf-8").replace("tools/paint_clutter.py", "tools/paint_reeds_model.py")
    toml.write_text(text, encoding="utf-8")
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(files)
