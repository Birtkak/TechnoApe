#!/usr/bin/env python3
"""Make the lightning rod's model ([draft], engine::lightning): data/models/lightning rod.toml and its .png, at 32 pixels a
metre, with tools/paint_building.py's painter. A slim copper rod the cell's height, so rods stack into a mast; a collar at
its foot and a sharpened tip. Its files go on data/drafts.txt.

    python -I tools/paint_rod.py
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import paint_building as pb  # noqa: E402
import paint_clutter as pc  # noqa: E402


def lightning_rod():
    m = pb.Built("lightning rod")
    copper = lambda seed: pb.metal(seed, None, "copper nugget")  # noqa: E731
    m.box((12.5, 0, 12.5), (7, 2, 7), copper("lightning rod collar"))
    m.box((14.5, 2, 14.5), (3, 26, 3), copper("lightning rod"))
    m.box((15, 28, 15), (2, 3, 2), copper("lightning rod tip"))
    m.box((15.5, 31, 15.5), (1, 1, 1), copper("lightning rod point"))
    return m.write("copper", "a slim copper rod the cell's height on a collar, sharpened at its top; rods stack into a mast")


if __name__ == "__main__":
    files = lightning_rod()
    drafts = pc.DATA / "drafts.txt"
    have = drafts.read_text(encoding="utf-8").splitlines()
    drafts.write_text("\n".join(have + [f for f in files if f not in have]) + "\n", encoding="utf-8")
    print(f"{len(files)} files")
