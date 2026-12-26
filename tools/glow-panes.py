"""Gives the screens and windows of models their own light: a second pane a hair before the painted one, in a part of its own. Without it a lit
screen is only paint, and goes dark with the night.

    python tools/glow-panes.py [name ...]      # no name: every one below; a model that has such a part already is left as it is

"glow" is always lit; "glow fire" is there only while the machine works (crates/client/src/models.rs), so the dark pane shows when it stops.
"""
import pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent / "data/models"
FRONT, SLOPE = (0, 0, -0.12), (-0.05, 0.11, 0)

# name: the part, which of its body's boxes, how far the pane lies before them (px)
PANES = {
    "floodlight lit": ("glow", range(67, 83), FRONT),
    "floodlight dim": ("glow", range(67, 83), FRONT),
    "screen lit": ("glow", (18,), FRONT),
    "cockpit": ("glow", range(22, 25), SLOPE),
    "mission control": ("glow fire", (3, 4, 5, 9), FRONT),
    "machining centre": ("glow fire", (11, 16), FRONT),
    "industrial assembler": ("glow fire", (11, 25), FRONT),
    "mass driver": ("glow fire", range(6, 10), FRONT),
    "drone console": ("glow fire", (3,), FRONT),
    "helium extractor": ("glow fire", (27,), FRONT),
}


def glowing(text, part, boxes, by):
    head, *blocks = text.split("[[part.boxes]]")
    tail = ""
    # (the body is the first part: what follows its last box is another part, a clip or a state)
    last = next(i for i, b in enumerate(blocks) if "\n[" in b or i == len(blocks) - 1)
    cut = blocks[last].find("\n[")
    if cut >= 0:
        blocks[last], tail = blocks[last][:cut], blocks[last][cut:]
    body, rest = blocks[: last + 1], blocks[last + 1 :]

    def before(block):
        at = [float(v) for v in re.search(r"at = \[(.*?)\]", block)[1].split(",")]
        return re.sub(r"at = \[.*?\]", f"at = {[round(a + b, 3) for a, b in zip(at, by)]}", block, count=1)

    pane = f'[[part]]\nname = "{part}"\nparent = "body"\nat = [0, 0, 0]\npivot = [0, 0, 0]\nbox = [1, 1, 1]\nvoxels = "."\n\n'
    pane += "\n\n".join("[[part.boxes]]" + before(body[i]).rstrip() for i in boxes)
    whole = head + "".join("[[part.boxes]]" + b for b in body)
    rest = "".join("[[part.boxes]]" + b for b in rest)
    return whole.rstrip() + "\n\n" + pane + "\n" + ("\n" + (tail + rest).strip() + "\n" if (tail + rest).strip() else "")


if __name__ == "__main__":
    for name in sys.argv[1:] or PANES:
        path = ROOT / f"{name}.toml"
        text = path.read_text(encoding="utf-8")
        part, boxes, by = PANES[name]
        if f'name = "{part}"' in text:
            print(f"{name}: glows already")
            continue
        path.write_text(glowing(text, part, boxes, by), encoding="utf-8", newline="\n")
        print(f"{name}: glows")
