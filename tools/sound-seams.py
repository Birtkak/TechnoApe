"""Checks that every looping recording goes round without a jump at its seam.

    python -I tools/sound-seams.py            the loops of data/sounds.toml that have data/sounds/<row>.wav
    python -I tools/sound-seams.py selftest   a seam that clicks and one that jumps in level are caught

A held loop plays its `<row>.wav` round and round (audio.rs `Msg::Hold`), so its last sample runs into its
first. A seam passes when the step across it is no bigger than the file's own steps (its 99.9th percentile
sample to sample), and the loudness of the 50 ms either side differs no more than neighbouring 50 ms windows
inside it do (their 99th percentile, at least 3 dB). Prints one JSON line; exit 1 names the loops that fail.
"""
import json
import sys
import tomllib

import numpy as np
from scipy.io import wavfile


def seam(y, rate):
    """(ok, numbers) for a loop `y` of samples."""
    d = np.abs(np.diff(y))
    step, typical = abs(float(y[0] - y[-1])), float(np.percentile(d, 99.9))
    w = int(rate * 0.05)
    db = 20 * np.log10(np.sqrt(np.convolve(y * y, np.ones(w) / w, "valid")[::w]) + 1e-9)
    inner = float(max(3.0, np.percentile(np.abs(np.diff(db)), 99)))
    edge = lambda a: 20 * np.log10(np.sqrt(np.mean(a * a)) + 1e-9)
    jump = abs(edge(y[-w:]) - edge(y[:w]))
    return bool(step <= typical and jump <= inner), {"step": round(step, 4), "typical_step": round(typical, 4), "level_jump_db": round(float(jump), 2), "allowed_db": round(inner, 2)}


def selftest():
    rate, t = 48000, np.arange(48000) / 48000
    rng = np.random.default_rng(1)
    good = 0.3 * np.sin(2 * np.pi * 100 * t)  # 100 whole rounds in a second: goes round clean
    click = 0.3 * np.sin(2 * np.pi * 100.25 * t)  # ends a quarter round out: a click
    noise = rng.normal(0, 0.1, 48000)
    level = noise * np.linspace(1.0, 0.25, 48000)  # 12 dB quieter at the end than at the start
    assert seam(good, rate)[0], seam(good, rate)
    assert seam(noise, rate)[0], seam(noise, rate)
    assert not seam(click, rate)[0], "a click is caught"
    assert not seam(level, rate)[0], "a jump in level is caught"
    print(json.dumps({"selftest": "ok"}))


def main():
    rows = tomllib.load(open("data/sounds.toml", "rb"))["sound"]
    out, bad = [], []
    for r in rows:
        if not r.get("loop"):
            continue
        try:
            rate, y = wavfile.read(f"data/sounds/{r['name']}.wav")
        except FileNotFoundError:
            continue
        y = y.astype(np.float64) / (32768.0 if y.dtype == np.int16 else 1.0)
        ok, n = seam(y, rate)
        out.append({"row": r["name"], "ok": ok, **n})
        if not ok:
            bad.append(r["name"])
    print(json.dumps({"loops": out, "failed": bad}))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    selftest() if sys.argv[1:] == ["selftest"] else main()
