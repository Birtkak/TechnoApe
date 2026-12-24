"""Sets machine models moving: takes the named boxes of a still model into a part of their own and gives it a clip, sparks, steam and a light at work.

    python tools/model-motion.py [name ...]      # no name: every one below; a model that has a [[clip]] or [[state]] already is left as it is

The boxes keep their paint, so no picture changes. Run it again after tools/box-models.py has drawn one of these anew. A machine that no other message sets
going plays `working` while its signal light is green (crates/client/src/glints.rs).
"""
import pathlib, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent / "data/models"
X, Y, Z = 0, 1, 2


def turning(part, boxes, axis, centre, seconds):
    """Boxes that turn round `axis` through `centre` (px), once in so many seconds (below zero: the other way)."""
    return dict(part=part, boxes=boxes, axis=axis, centre=centre, s=seconds)


def climbing(part, boxes, px, seconds):
    """Boxes that go up by `px`, their pitch, and begin again: a chain."""
    return dict(part=part, boxes=boxes, up=px, s=seconds)


# name: its moving parts; what comes off it, each (effect, where in px); its light at work (where in px, colour, strength); events (part of the clip's time, effect, where)
MOVES = {
    "diesel generator": dict(move=[turning("fan", range(9, 13), X, (30, 13, 16), 0.6)], fx=[("exhaust", (7.6, 32, 16))]),
    "quarry": dict(move=[turning("wheel", range(8, 24), X, (16, 14, -9.5), 5)], fx=[("grit", (16, 4, -12)), ("exhaust", (22, 32, 21))]),
    "tunnel borer": dict(move=[turning("head", range(13, 53), Z, (16, 16, -4), 4)], fx=[("grit", (16, 6, -8))]),
    "bucket elevator": dict(move=[climbing("up", (16, 18, 20, 22), 8, 1.2), climbing("down", (17, 19, 21, 23), -8, 1.2)]),
    "ice borer": dict(move=[turning("string", range(15, 34), Y, (16, 14, -8), 1.6)], fx=[("steam", (16, 2, -8))]),
    "methane pump": dict(move=[turning("wheels", range(4, 12), X, (16, 9, 16), 1.2)], fx=[("steam wisp", (16, 31, 16))]),
    "plume catcher": dict(move=[turning("drum", range(7, 15), Y, (16, 24, 16), 3)], fx=[("steam wisp", (16, 33, 16))]),
    "fuel works": dict(move=[turning("rolls", range(2, 10), X, (16, 8, 20), 1.6)], fx=[("steam wisp", (9, 30, 21))]),
    "vent turbine": dict(move=[turning("blades", range(4, 9), Y, (16, 7, 16), 0.8)], fx=[("steam", (16, 32, 16))]),
    "geyser turbine": dict(fx=[("steam", (16, 26, 16))]),
    "fuel loader": dict(move=[turning("reel", range(12, 17), Z, (14, 11.5, 9.5), 2)]),
    "life support unit": dict(move=[turning("fan", range(11, 15), Z, (21, 18, 14.4), 0.5)]),
    "steam plant": dict(fx=[("smoke", (8, 98, 80)), ("steam", (24, 98, 80))], light=((12, 24, -6), "ember glow", 0.8)),
    "helium extractor": dict(fx=[("steam wisp", (16, 27, 16))], light=((16, 14, -2), "ember glow", 0.7)),
    "plastic works": dict(fx=[("exhaust", (29, 29, 25))], light=((16, 12, -2), "ember glow", 0.7)),
    "solar furnace": dict(fx=[("steam wisp", (16, 22, 16))], light=((16, 18, 16), "ember glow", 1.0)),
    "thorium reactor": dict(light=((16, 17, -6), "lamp", 0.8)),
    "fusion reactor": dict(light=((16, 17, -6), "blue lamp light", 1.2)),
    "uranium reactor": dict(light=((16, 16, -8), "blue lamp", 0.8)),
    "isotope column": dict(light=((16, 30, -2), "blue lamp lit", 0.6)),
    "flux mast": dict(length=2.4, events=[(0.3, "sparks", (16, 99.5, 16)), (1.5, "sparks", (16, 99.5, 16)), (1.8, "sparks", (16, 99.5, 16))], light=((16, 99.5, 16), "blue lamp light", 0.8)),
    # those that moved already: what comes off them, at the moment their clip strikes
    "assembler": dict(old=True, events=[(0.6, "weld", (16, 17, 16)), (1.1, "weld", (16, 17, 16))]),
    "industrial assembler": dict(old=True, events=[(0.3, "weld", (13, 17, 16)), (0.9, "weld", (19, 17, 16))]),
    "lathe": dict(old=True, fx=[("swarf", (14, 21, 13))]),
    "milling machine": dict(old=True, fx=[("swarf", (16, 20, 12))]),
    "hydraulic press": dict(old=True, events=[(0.8, "press puff", (16, 14, 4))]),
    "ball mill": dict(old=True, fx=[("grit", (28, 8, 16))]),
    "chemical reactor": dict(old=True, fx=[("steam wisp", (9, 46, 16))]),
    "steam turbine": dict(old=True, fx=[("steam wisp", (16, 33, 16))]),
}


def number(v):
    return f"{v:.3f}".rstrip("0").rstrip(".")


def eighths(px):
    """Where in a cell, as points and pivots are given: eighths of a metre."""
    return "[" + ", ".join(number(v / 4) for v in px) + "]"


def moved(name, m, text):
    head, *blocks = text.split("[[part.boxes]]")
    tail = ""
    if "\n[[" in blocks[-1]:
        i = blocks[-1].index("\n[[")
        blocks[-1], tail = blocks[-1][:i] + "\n", blocks[-1][i:]
    if not m.get("old"):
        assert head.count("[[part]]") == 1 and not tail.strip(), f"{name}: more than its body already"
    out, keys, taken = "", [], set()
    length = max([p["s"] for p in m.get("move", [])] + [m.get("length", 0)])
    for p in m.get("move", []):
        pivot = eighths(p["centre"]) if "centre" in p else "[0, 0, 0]"
        out += f'\n[[part]]\nname = "{p["part"]}"\nparent = "body"\nat = [0, 0, 0]\npivot = {pivot}\nbox = [1, 1, 1]\nvoxels = "."\n\n'
        out += "".join("[[part.boxes]]" + blocks[k].rstrip() + "\n\n" for k in p["boxes"])
        taken |= set(p["boxes"])
        assert abs(length / p["s"] - round(length / p["s"])) < 1e-6, f"{name}: its parts' times do not go into {length}"
        length_turns = round(length / p["s"])
        for k in range(length_turns):
            a, b = k * p["s"], (k + 1) * p["s"]
            if "up" in p:
                # (back at its foot in no time: the next bucket stands where this one was)
                keys += [(p["part"], a + (0.001 if k else 0), "move = [0, 0, 0]"), (p["part"], b, f"move = [0, {number(p['up'] / 4)}, 0]")]
            else:
                # (a quarter at a time: a turn is the short way round between two keys)
                for q in range(1 if k else 0, 5):
                    t = [0, 0, 0]
                    t[p["axis"]] = 360 * k + 90 * q
                    keys.append((p["part"], a + (b - a) * q / 4, f"turn = {t}"))
    body = head + "".join("[[part.boxes]]" + b for k, b in enumerate(blocks) if k not in taken)
    text = body.rstrip() + "\n" + out.rstrip() + "\n" + (tail.rstrip() + "\n" if tail.strip() else "")
    points, events = {}, []

    def point(at):
        return points.setdefault(at, f"work {len(points) + 1}")

    fx = [f'{{ effect = "{e}", point = "{point(at)}" }}' for e, at in m.get("fx", [])]
    events = [f'{{ t = {number(t)}, effect = "{e}", point = "{point(at)}" }}' for t, e, at in m.get("events", [])]
    light = m.get("light")
    light = f'light = {{ point = "{point(light[0])}", colour = "{light[1]}", strength = {light[2]} }}\n' if light else ""
    if m.get("old"):
        # (its clip and state are there: only what comes off it is added)
        assert text.count("\n[[clip]]") == 1 and "event = " not in text and "effects = " not in text, name
        if events:
            i = text.index("\n]", text.index("\n[[clip]]")) + 2
            text = text[:i] + f"\nevent = [{', '.join(events)}]" + text[i:]
        if fx:
            i = text.index('clip = "turn"\n', text.index('name = "working"')) + len('clip = "turn"\n')
            text = text[:i] + f"effects = [{', '.join(fx)}]\n" + text[i:]
    else:
        clip = length > 0
        text += "\n# working: while its signal light is green (tools/model-motion.py)\n"
        if clip:
            keys = keys or [("body", 0, "turn = [0, 0, 0]"), ("body", length, "turn = [0, 0, 0]")]
            text += f'[[clip]]\nname = "turn"\nlength = {number(length)}\nloop = true\nkey = [\n'
            text += "".join(f'  {{ part = "{p}", t = {number(t)}, {k} }},\n' for p, t, k in keys) + "]\n"
            text += f"event = [{', '.join(events)}]\n" if events else ""
            text += "\n"
        text += '[[state]]\nname = "working"\n' + ('clip = "turn"\n' if clip else "") + (f"effects = [{', '.join(fx)}]\n" if fx else "") + light
    for at, n in points.items():
        text += f'\n[[point]]\nname = "{n}"\npart = "body"\nat = {eighths(at)}\n'
    return text


for name in sys.argv[1:] or MOVES:
    path = ROOT / f"{name}.toml"
    text = path.read_text(encoding="utf-8")
    m = MOVES[name]
    if "work 1" in text or (not m.get("old") and ("[[clip]]" in text or "[[state]]" in text)):
        print(f"{name}: moves already")
        continue
    path.write_text(moved(name, m, text), encoding="utf-8", newline="\n")
    print(f"{name}: set moving")
