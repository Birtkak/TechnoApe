"""Paints the clothes' item models (ADR 0298, 0300: their pictures in a slot, in hand and in a pile) and the hide and
leather they are made of: painted boxes at 32 px a metre from data/palette.toml's colours only (ADR 0081), with
tools/paint_clutter.py's painter. Fibre is a straw weave (the reed ramp), leather a mottled brown with pale stitches
(the leather and cord ramps). Each garment stands facing +z, so its picture is seen from the front. Every file
goes on data/drafts.txt.

    python -I tools/paint_clothes.py
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from paint_clutter import DATA, Model, R, metal, rnd  # noqa: E402


def cloth(fibre, key, lift=0.0):
    """A face painter: fibre woven (every third row darker, a checker of light), leather mottled with a stitched
    edge; tops lighter, undersides darker."""

    def paint(face, x, y, w, h):
        shade = {"top": 1.0, "bottom": -1.5}.get(face, 0.0) + lift
        if fibre:
            t = 4.2 + (0.6 if (x + y) % 2 else -0.4) - (1.4 if y % 3 == 2 else 0.0)
            return R("reed", t + shade)
        if face == "side" and (x in (0, w - 1)) and y % 2 == 0 and h > 3:
            return R("cord", 5.5)
        return R("leather", 3.0 + 1.6 * rnd(key, face, x, y) + shade)

    return paint


def dark(base, t):
    return lambda face, x, y, w, h: R(base, t)


def shirt(m, fibre):
    # a tunic, its sleeves hanging: taller than wide, so its picture is seen from the front
    m.box((10, 0, 14), (12, 21, 4), cloth(fibre, "torso"))
    for k, x in enumerate((6, 22)):
        m.box((x, 9, 14), (4, 12, 4), cloth(fibre, ("sleeve", k), -0.3))
    # the neck's opening, dark, at the top of the front
    m.box((14, 18.75, 17.5), (4, 2, 1), dark("leather" if not fibre else "reed", 1))
    if not fibre:
        # a chestpiece: shoulder pads and laces down its front
        for k, x in enumerate((8, 19)):
            m.box((x, 19.5, 13.5), (5, 2, 5), cloth(False, ("pad", k), 0.6))
        for y in range(6, 18, 3):
            m.box((15, y, 18), (2, 1, 1), dark("cord", 5))


def pants(m, fibre):
    m.box((10, 15, 14), (12, 3, 4), cloth(fibre, "waist", 0.4))
    for k, x in enumerate((10, 17)):
        m.box((x, 0, 14), (5, 15, 4), cloth(fibre, ("leg", k)))
    m.box((9.5, 17.25, 13.5), (13, 1, 5), dark("cord" if not fibre else "reed", 2 if fibre else 4))


def boots(m, fibre):
    for k, x in enumerate((5, 18)):
        m.box((x + 3, 3, 14), (5, 8, 5), cloth(fibre, ("shaft", k)))
        # the foot on a sole a little wider: no two faces on one plane (they flicker)
        m.box((x, 1, 14), (8, 2, 5), cloth(fibre, ("foot", k), -0.4))
        m.box((x - 0.5, 0, 13.5), (9, 1, 6), dark("leather", 0.5))


def cap(m, fibre):
    m.box((8, 0, 11), (16, 1, 11), cloth(fibre, "brim", -0.3))
    m.box((10, 1, 12), (12, 5, 9), cloth(fibre, "crown"))
    m.box((12, 6, 13.5), (8, 1, 6), cloth(fibre, "top", 0.5))


def copper(m, part, ramp="copper nugget"):
    """Copper armour (ADR 0402): the leather piece, plates over it with rivets along their edges, the leather showing between;
    iron's and steel's the same in their metal (ADR 0480)."""
    def plate(key, lift=0.0):
        beaten = metal(key, ramp=ramp)

        def paint(face, x, y, w, h):
            if face == "side" and w > 3 and h > 2 and y == 1 and x % 3 == 1:
                return R(ramp, 7)
            return R(ramp, 1.5) if face == "side" and h > 3 and y == h - 1 else beaten(face, x, y, w, h)
        return paint
    if part == "helmet":
        m.box((9, 0, 10), (14, 3, 12), cloth(False, "band"))
        m.box((8.5, 2, 9.5), (15, 6, 13), plate("bowl"))
        m.box((10.5, 8, 11.5), (11, 2, 9), plate("crown"))
        m.box((14.5, 2.5, 8.75), (3, 9, 15), plate("crest"))
        m.box((15, -2, 22), (2, 5, 1), plate("nose"))
    elif part == "chestplate":
        m.box((10, 0, 14), (12, 21, 4), cloth(False, "torso"))
        for k, y in enumerate([1, 5]):
            m.box((9.5, y, 13.5 - 0.1 * k), (13, 4, 5), plate(("belly", k)))
        m.box((9, 9.5, 13), (14, 10, 6), plate("breast"))
        m.box((15.5, 10, 18.5), (1, 9, 1), plate("ridge"))
        for k, x in enumerate((4.5, 21.5)):
            m.box((x + 1, 8, 14), (4, 10, 4), cloth(False, ("sleeve", k)))
            m.box((x, 16, 12.75), (6, 6, 6), plate(("shoulder", k)))
    elif part == "leggings":
        m.box((10, 15, 14), (12, 3, 4), cloth(False, "waist", 0.4))
        for k, x in enumerate((10, 17)):
            m.box((x, 0, 14), (5, 15, 4), cloth(False, ("leg", k)))
            m.box((x - 0.5, 8.5, 13.5), (6, 6, 5), plate(("thigh", k)))
            m.box((x - 0.25, 1, 13.75), (5, 5, 5), plate(("shin", k)))
            m.box((x + 1, 6, 17), (3, 3, 2), plate(("knee", k)))
    else:
        for k, x in enumerate((5, 18)):
            m.box((x + 3, 3, 14), (5, 8, 5), cloth(False, ("shaft", k)))
            m.box((x + 2.5, 4, 13.5), (6, 5, 6), plate(("greave", k)))
            m.box((x - 0.25, 1, 13.75), (9, 3, 5), plate(("toe", k)))
            m.box((x - 0.5, 0, 13.5), (9, 1, 6), dark("leather", 0.5))


def make():
    written = []
    for part in ("helmet", "chestplate", "leggings", "boots"):
        m = Model(f"copper {part}", w=128)
        copper(m, part)
        written += m.write("copper", f"copper {part}: riveted plates on leather", item=0.6)
        for metal, ramp in (("iron", "wrought iron"), ("steel", "steel")):
            m = Model(f"{metal} {part}", w=128)
            copper(m, part, ramp)
            written += m.write("iron", f"{metal} {part}: riveted plates on leather", item=0.6)
    for fibre in (True, False):
        stuff = "fibre" if fibre else "leather"
        look = "savanna grass" if fibre else "mud"
        for part, draw, note, top in [("cap", cap, "a cap with a brim", None), ("shirt" if fibre else "chestpiece", shirt, "a shirt" if fibre else "a laced chestpiece with shoulder pads", None),
                                      ("pants", pants, "a pair of pants", None), ("boots", boots, "a pair of boots", None)]:
            m = Model(f"{stuff} {part}")
            draw(m, fibre)
            written += m.write(look, f"{note} of {'woven fibre' if fibre else 'leather'}", item=0.6)
    # a hide: an uneven sheet with its fur side up; leather: a folded square of it
    m = Model("hide", w=128)
    for k, (x, z, sx, sz) in enumerate([(6, 8, 20, 16), (4, 11, 2, 10), (26, 10, 2, 11), (10, 6, 12, 2), (11, 24, 10, 2)]):
        m.box((x, 0, z), (sx, 1, sz), lambda face, x, y, w, h, k=k: R("leather", (4.5 if face == "top" else 2.0) + 1.2 * rnd("hide", k, x, y)))
    written += m.write("mud", "an animal's hide, fur side up", item=0.6)
    m = Model("leather")
    m.box((8, 0, 9), (16, 2, 14), cloth(False, "sheet"))
    m.box((8, 2, 9), (16, 1, 7), cloth(False, "fold", 0.6))
    written += m.write("mud", "a folded piece of leather", item=0.5)
    return written


if __name__ == "__main__":
    files = make()
    drafts = DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
