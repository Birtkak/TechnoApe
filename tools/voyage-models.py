"""Draws what a long trip is spent with (data/models/*.toml and .png: the sleeping pod, the garden bed) with tools/box-models.py's kit.

    python tools/voyage-models.py [name ...]    # draws them, adds them to data/drafts.txt; no name: every one below

A sleeping pod is two cells long as the bed is, its head end at the model's z 32.
"""
import importlib.util, pathlib, sys

spec = importlib.util.spec_from_file_location("box_models", pathlib.Path(__file__).with_name("box-models.py"))
box = importlib.util.module_from_spec(spec)
spec.loader.exec_module(box)

SHELL, FRAME, PAD, LIGHT = "white petal rich", "steel rich", "indigo rich", "foxfire"


def quilted(f):
    """Pads sewn across, a dark seam between two."""
    for y in range(f.h):
        for x in range(f.w):
            f.set(x, y, PAD, 2 if y % 6 == 0 else 5 if y % 6 == 1 else 4)


def strip(at):
    """A line of light along a side."""
    return lambda f: f.rect(1, at, f.w - 2, 1, LIGHT, 5)


def tub(k, z, long):
    """The pod's tub from `z` on: plinth, floor, pad, and walls that lean out to a steel rail."""
    k.box((4, 0, z), (24, 3, long), FRAME, 2)
    k.box((3.5, 3, z), (25, 3, long), SHELL, 5, side=strip(1))
    k.box((4, 6, z), (24, 2, long), PAD, 4, top=quilted)
    for x in (0.5, 28.5):
        k.box((x, 5, z), (3, 7, long), SHELL, 6)
        k.box((x - 0.25, 12, z), (3, 1, long), FRAME, 5)


def foot(k):
    tub(k, 0, 32)
    k.box((1, 2.9, -0.02), (30, 10, 3), SHELL, 6, front=lambda f: f.rect(8, 4, f.w - 16, 2, LIGHT, 5))
    # the lid, slid open over the feet
    for n, (y, x, w) in enumerate(((13, 1, 30), (15, 4, 24), (17, 9, 14))):
        k.box((x, y, 1 + n), (w, 2, 17 - n), SHELL, 6 - n % 2, top=lambda f: f.rect(3, 3, f.w - 6, f.h - 6, "water rich", 5))


def head(k):
    tub(k, 0, 32)
    k.box((7, 8, 21), (18, 2, 8), "white petal rich", 7)
    # the hood behind the head, a screen in it
    k.box((1, 2.9, 29.02), (30, 16, 3), SHELL, 6, front=lambda f: (f.rect(9, 3, 12, 6, "water rich", 2), f.rect(10, 5, 4, 1, LIGHT, 5), f.rect(10, 7, 8, 1, LIGHT, 4)))
    k.box((3, 18.85, 27), (26, 2, 5), SHELL, 5, foot=lambda f: f.rect(3, 2, f.w - 6, 1, LIGHT, 5))
    for x in (0.6, 28.4):
        k.box((x, 13, 26), (3, 6, 5), FRAME, 5)


def small(k):
    """Both halves as the thing in hand, half as large."""
    k.box((9, 3, 1.5), (14, 3, 29), SHELL, 5, side=strip(1))
    k.box((10, 6, 2), (12, 1, 28), PAD, 4, top=quilted)
    for x in (8, 22):
        k.box((x, 5, 1), (2, 4, 30), SHELL, 6)
    k.box((9, 9, 2), (14, 2, 9), SHELL, 6, top=lambda f: f.rect(2, 2, f.w - 4, f.h - 4, "water rich", 5))
    k.box((8.5, 4.9, 29.25), (15, 8, 2), SHELL, 6, front=lambda f: f.rect(4, 2, 7, 3, "water rich", 2))


def garden(k):
    """A tray of dark soil on a water tank that shows how full it is, lit from its rim."""
    def side(f):
        f.rect(4, 12, f.w - 8, 10, FRAME, 2)
        f.rect(5, 13, f.w - 10, 8, "water rich", 3)
        f.rect(5, 13, f.w - 10, 1, "water rich", 6)
        for x in range(8, f.w - 6, 5):
            f.rect(x, 16 + x % 3, 1, 1, "water rich", 7)
        f.rect(1, 3, f.w - 2, 1, LIGHT, 5)

    def soil(f):
        for y in range(f.h):
            for x in range(f.w):
                f.set(x, y, "dirt", 0 + k.rnd.choice((0, 1, 1, 2)) if x % 8 else 0)
    k.box((0, 0, 0), (32, 30, 32), SHELL, 5, side=side)
    k.box((2, 29.95, 2), (28, 2, 28), "dirt", 1, top=soil)
    for at, size in (((0, 30, 0), (32, 2, 2)), ((0, 30, 30), (32, 2, 2)), ((0, 30, 2), (2, 2, 28)), ((30, 30, 2), (2, 2, 28))):
        k.box(at, size, FRAME, 5)


MODELS = {
    "sleeping pod foot": ("its foot half: a padded tub, its lid slid open", foot),
    "sleeping pod head": ("its head half: a pillow under a lit hood", head),
    "sleeping pod": ("the pod in hand", small),
    "garden bed": ("a tray of soil on its own water tank", garden),
}

if __name__ == "__main__":
    for n in sys.argv[1:] or MODELS:
        k = box.Kit(n, MODELS[n][0])
        MODELS[n][1](k)
        k.tool = "tools/voyage-models.py"
        k.write()
        print(n, len(k.boxes), "boxes")
