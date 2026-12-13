#!/usr/bin/env python3
"""Frame a flat-world scene once, for reading a block or model in the game.

The game's own `run=stand place=...` shots are easy to miss: a line placed around the spawn can sit behind the
camera, and the pose that shows it is not obvious. This tool lays a small stone floor with a copper-pipe cross, a
clear-pipe line and a cable line on it, tries a few overhead poses, scores each sheet for copper and glass pixels,
and writes the best frame (and optionally the game's GIF) under `out/`.

    python -I tools/scene_shot.py --scene pipes
    python -I tools/scene_shot.py --scene pipes --gif out/scene-pipes.gif
    python -I tools/scene_shot.py --model "clear pipe@flow"
    python -I tools/scene_shot.py --check

The scene is around the spawn on the flat world, so it needs no `at=`; an empty sheet is a failure, not a picture.
"""
import argparse
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "out"
EXE = ROOT / "target" / "play" / "technoape.exe"
if not EXE.is_file():
    EXE = ROOT / "build" / "TechnoApe.exe"

# Flat-world place cells: di (i), dj (j), dl (layer), block. A stone floor at layer 1, then the exhibits at 2.
def scene_place(scene: str) -> str:
    cells = []
    for i in range(-5, 6):
        for j in range(-5, 6):
            cells.append(f"{i}:{j}:1:stone")
    if scene in ("pipes", "all"):
        for i in range(-4, 5):
            cells.append(f"{i}:-3:2:copper_pipe")
        for j in range(-4, 5):
            cells.append(f"-3:{j}:2:copper_pipe")
        for i in range(-4, 5):
            cells.append(f"{i}:3:2:clear_copper_pipe")
        for j in range(-4, 5):
            cells.append(f"3:{j}:2:copper_cable")
    if scene in ("cables", "all"):
        for i in range(-4, 5):
            cells.append(f"{i}:-1:2:thick_cable")
        for j in range(-4, 5):
            cells.append(f"-1:{j}:2:copper_cable")
    if scene in ("clear", "all"):
        for i in (-1, 0, 1):
            for j in (-1, 0, 1):
                cells.append(f"{i}:{j}:2:clear_copper_pipe")
        for i in (-2, 2):
            for j in (-2, -1, 0, 1, 2):
                cells.append(f"{i}:{j}:2:copper_pipe")
        for j in (-2, 2):
            for i in (-1, 0, 1):
                cells.append(f"{i}:{j}:2:copper_pipe")
    if scene == "clearline":
        for i in (-3, -2, -1, 0, 1, 2, 3):
            cells.append(f"{i}:0:2:clear_copper_pipe")
        for i in (-4, 4):
            cells.append(f"{i}:0:2:copper_pipe")
    if scene == "parts":
        for i, name in enumerate(["safety_valve", "boiler_intake", "shaft_outlet", "generator", "steel_boiler_interface"]):
            cells.append(f"{i - 2}:0:2:{name}")
    return ",".join(cells)

# The overview: high and down, the whole floor in frame. `--close` steps in for the flange detail, `--auto` tries
# a few poses and keeps the one with the most pipe pixels.
OVERVIEW = [(12, -75, 0)]
CLOSE = [(3, -18, 0), (3, -18, 90), (5, -35, 0), (5, -35, 90)]
AUTO = OVERVIEW + [(12, -75, 90)] + CLOSE + [(8, -55, 0), (8, -55, 90)]

def score(img: Image.Image) -> int:
    """How many copper, teal and dark-bore pixels the frame has: a scene of only grass and sky scores 0."""
    a = np.asarray(img.convert("RGB"), dtype=np.int16)
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    copper = (r > 90) & (r > g * 1.08) & (b < 110)     # orange to dark bronze
    teal = (g > 70) & (b > 55) & (g > b * 1.05) & (g > r * 1.02)  # water, not blue-grey stone or sky
    dark = (r < 40) & (g < 40) & (b < 40)              # the bore
    return int(3 * copper.sum() + 2 * teal.sum() + dark.sum())

def run_shot(args, out: Path, gif: Path | None) -> bool:
    sheet = out.with_name(out.stem + "-sheet.png")
    cmd = [str(EXE), "run=stand", "quick=1", "flat=1", "planet=768", "save=0",
           f"eye={args.eye}", f"pitch={args.pitch}", f"yaw={args.yaw}", "time=0", "weather=clear",
           "creatures=0", "flow=0", "capture_ms=400", "capture_w=1280", f"sheet={sheet}", f"place={args.place}"]
    if gif:
        cmd.append(f"gif={gif}")
    p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if p.returncode != 0 or not sheet.is_file():
        print(p.stdout[-2000:] + p.stderr[-2000:], file=sys.stderr)
        return False
    whole = Image.open(sheet).convert("RGB")
    frame = whole.crop((0, 0, min(1280, whole.width), min(720, whole.height)))
    frame.save(out)
    return True

def model_shot(model: str, out: Path) -> int:
    cmd = [str(EXE), "run=stand", "quick=1", "flat=1", "planet=768", "save=0", "eye=2", "pitch=-10", "yaw=0",
           "time=0", "weather=clear", "creatures=0", "flow=0", "capture_ms=300", "capture_w=960",
           f"sheet={out.with_name(out.stem + '-sheet.png')}", f"model={model}"]
    p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if p.returncode != 0:
        print(p.stdout[-2000:] + p.stderr[-2000:], file=sys.stderr)
        return 0
    sheet = out.with_name(out.stem + "-sheet.png")
    if not sheet.is_file():
        return 0
    whole = Image.open(sheet).convert("RGB")
    frame = whole.crop((0, 0, min(960, whole.width), min(540, whole.height)))
    frame.save(out)
    return score(frame)

def check() -> int:
    for scene in ("pipes", "cables", "parts"):
        place = scene_place(scene)
        assert place and place.count(":") >= 12, scene
        assert place.count(",") > 20, scene
        assert "stone" in place
    assert "copper_pipe" in scene_place("pipes") and "clear_copper_pipe" in scene_place("pipes")
    assert "clear_copper_pipe" not in scene_place("cables")
    # the score must tell a block from grass: no false copper/teal in the lawn
    from PIL import ImageDraw
    lawn = Image.new("RGB", (100, 100), (60, 140, 40))
    assert score(lawn) == 0, score(lawn)
    copper = lawn.copy()
    ImageDraw.Draw(copper).rectangle((10, 10, 40, 40), fill=(180, 100, 45))
    assert score(copper) > 1000, score(copper)
    water = lawn.copy()
    ImageDraw.Draw(water).rectangle((50, 50, 80, 80), fill=(45, 150, 120))
    assert score(water) > 500, score(water)
    print("scene_shot: ok")
    return 0

def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--scene", choices=["pipes", "cables", "clear", "clearline", "parts", "all"], default="pipes")
    ap.add_argument("--model", help="a model file name, optionally @state; no floor or place")
    ap.add_argument("--gif", type=Path, help="also write the game's GIF here")
    ap.add_argument("--out", type=Path)
    ap.add_argument("--check", action="store_true", help="validate the place strings without running the game")
    ap.add_argument("--close", action="store_true", help="step in for a flange/water close-up")
    ap.add_argument("--auto", action="store_true", help="try every pose and keep the busiest")
    ns = ap.parse_args()
    if ns.check:
        return check()
    OUT.mkdir(exist_ok=True)
    if ns.model:
        out = ns.out or OUT / f"scene-{ns.model.split('@')[0].replace(' ', '-')}.png"
        n = model_shot(ns.model, out)
        print(f"best {out}  score={n}")
        return 0 if n > 20000 else 1
    ns.place = scene_place(ns.scene)
    out = ns.out or OUT / f"scene-{ns.scene}.png"
    best = None
    poses = AUTO if ns.auto else (CLOSE if ns.close else OVERVIEW)
    for i, (eye, pitch, yaw) in enumerate(poses):
        ns.eye, ns.pitch, ns.yaw = eye, pitch, yaw
        cand = out.with_name(f"{out.stem}-{i}.png")
        if not run_shot(ns, cand, ns.gif if i == 0 else None):
            continue
        n = score(Image.open(cand))
        print(f"{cand}  eye={eye} pitch={pitch} yaw={yaw}  score={n}")
        if best is None or n > best[0]:
            best = (n, cand)
    if not best:
        print("scene_shot: no shot was written", file=sys.stderr)
        return 1
    best[1].replace(out)
    print(f"best {out}  score={best[0]}")
    if ns.gif and not ns.gif.is_file():
        print(f"scene_shot: the game wrote no GIF at {ns.gif}", file=sys.stderr)
    return 0 if best[0] > 20000 else 1

if __name__ == "__main__":
    raise SystemExit(main())
