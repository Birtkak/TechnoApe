"""Paint the wild potato, the wild carrot, the flowers and the flint as real box models with their painted parts.

    python -I tools/paint_crops_flint.py

The crops keep their painted planes (a clump of leaves) but get real stalks, leaves, flowers and roots around them,
as the reeds do (bugs/2026-12-06_14-06-25); the flowers are stems and heads a flower bed reads at a glance; the flint
is twice the shard it was, with its chalky rind and glassy face (the developer: "make flint pick ups bigger and
better looking").
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_clutter as pc  # noqa: E402


def leaf_boxes(m, ramp, seed, n, at, spread, size, lift=0.6):
    """`n` small leaves fanned out of the base, each tilted its own way."""
    for k in range(n):
        x = at[0] + spread * (k / max(1, n - 1) - 0.5) * 2
        z = at[1] + (pc.rnd(seed, k, "z") - 0.5) * spread
        m.box((x, at[2] + pc.rnd(seed, k, "y") * 3, z), size, pc.rock(ramp, (seed, k), lift), (0, 0, (pc.rnd(seed, k, "t") - 0.5) * 70))


def wild_potato():
    """A potato plant in flower: its leafy clump crossed in three planes, six real leaves fanning round it, three
    purple flowers on their stems, and a tuber showing at the soil."""
    m = pc.Model("wild potato", w=96)
    pc.crossed(m, 22, 16, lambda k: pc.sprig("potato leaf", ("wild potato", k), 0.9, "potato flower"), turns=(0, 60, 120))
    leaf_boxes(m, "potato leaf", "wild potato leaf", 6, (16, 16, 0), 8, (5, 1, 3))
    for k, (x, z, h) in enumerate([(11, 12, 9), (20, 14, 8), (15, 21, 7)]):
        m.box((x, 0, z), (1, h, 1), pc.rock("potato leaf", ("wild potato stem", k), 0.4))
        m.box((x - 1, h, z), (3, 2, 3), pc.rock("potato flower", ("wild potato bloom", k), 0.8))
    m.box((10, 0, 18), (4, 3, 4), pc.rock("potato skin", "wild tuber", 0.6))
    return m.write("grass", "a potato plant in flower, its leaves and blooms round the clump, a tuber showing")


def wild_carrot():
    """A carrot's feathery leaves in two crossed planes (with their gaps), six real leaves, three stems under white
    umbels and the orange root's shoulder at the soil."""
    m = pc.Model("wild carrot", w=96)
    pc.crossed(m, 14, 10, lambda k: pc.sprig("carrot leaf", ("wild carrot", k), 0.85, holes=0.3))
    leaf_boxes(m, "carrot leaf", "wild carrot leaf", 6, (16, 16, 0), 7, (2, 1, 5))
    for k, (x, z, h) in enumerate([(13, 14, 23), (18, 17, 19), (12, 19, 17)]):
        m.box((x, 0, z), (1, h, 1), pc.rock("carrot leaf", ("wild carrot stem", k), 0.5))
        m.box((x - 3, h, z - 3), (7, 1, 7), pc.umbel(("wild carrot umbel", k)))
    m.box((14, 0, 15), (4, 2, 4), pc.rock("carrot root", "wild carrot root", 1.0))
    return m.write("grass", "feathery leaves, white umbels and the orange root's shoulder")


def flowers():
    """A bed of four flowers: a green stem each, a box of petals round a dark eye, and leaves at the base."""
    m = pc.Model("flowers", w=128)
    kinds = [("yellow petal", "twig"), ("white petal", "twig"), ("red petal", "twig"), ("yellow petal", "twig")]
    for k, (x, z, h, (petal, eye)) in enumerate([
        (9, 11, 12, kinds[0]), (17, 9, 15, kinds[1]), (13, 20, 10, kinds[2]), (22, 17, 13, kinds[3]),
    ]):
        m.box((x, 0, z), (1, h, 1), pc.rock("fern", ("flower stem", k), 0.3))
        m.box((x - 1, h, z - 1), (4, 3, 4), pc.rock(petal, ("flower head", k), 1.2))
        m.box((x + 0.5, h + 1, z + 0.5), (1, 1, 1), pc.rock(eye, ("flower eye", k), 0.6))
        m.box((x - 2, 1, z), (2, 1, 4), pc.rock("fern", ("flower leaf", k), 0.5), (0, 0, 25))
    return m.write("grass", "four flowers on their stems, petals round a dark eye")


def flint():
    """A broken flint nodule twice the old shard: the chalky rind round it, the dark glassy face of the fresh break,
    a ridge and two chips beside it."""
    m = pc.Model("flint", w=96)
    m.box((9, 0, 11), (11, 5, 10), pc.stone("flint rind", "flint cortex"), (0, 30, 0))
    m.box((10, 5, 12), (5, 2, 6), pc.stone("flint ridge", "flint cortex"), (0, 30, 0))
    m.box((12, 0, 13), (7, 4, 6), pc.flint("flint"), (0, 30, 0))
    m.box((17, 0, 10), (4, 2, 4), pc.flint("chip"), (0, 75, 0))
    m.box((8, 0, 19), (3, 1, 3), pc.flint("chip small"), (0, 20, 0))
    return m.write("slate", "a broken flint nodule, its rind and glassy face, chips beside it", item=0.7)


if __name__ == "__main__":
    written = []
    written += wild_potato()
    written += wild_carrot()
    written += flowers()
    written += flint()
    # the header says which tool paints them (the Studio shows it)
    for name in ["wild potato", "wild carrot", "flowers", "flint"]:
        toml = pc.OUT / f"{name}.toml"
        text = toml.read_text(encoding="utf-8").replace("tools/paint_clutter.py", "tools/paint_crops_flint.py")
        toml.write_text(text, encoding="utf-8")
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in written if f not in have]) + "\n", encoding="utf-8")
    print(written)
