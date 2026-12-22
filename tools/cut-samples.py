"""Cuts the BigSoundBank recordings (CC0) the developer picked on 2026-12-22 into takes for data/sounds/.

    python -I tools/cut-samples.py <folder of the sources as <ID>.wav, 48 kHz mono> <the rows as they sound now> <out folder>

The sources are decoded by ffmpeg (`-ac 1 -ar 48000 -c:a pcm_f32le`) and named by their BigSoundBank ID (0039.wav). The second
folder holds each row's present takes as heard, `<row>.<k>.wav` with the row's `gain` in them: a new take is made as loud as they
are by the loudest 100 ms (a loop by its mean), since the bank multiplies a recording by the row's `gain`. Written 48 kHz, mono,
16 bit. `tools/sound-seams.py` checks loops once they lie in data/sounds/. Prints a JSON line a file.
"""
import glob
import json
import os
import sys
import tomllib

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfiltfilt

RATE = 48000
SRC, NOW, OUT = sys.argv[1:4]
ROWS = {r["name"]: r for r in tomllib.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../data/sounds.toml"), "rb"))["sound"]}

# <out name>: (row it is measured against, low cut in Hz, [(source ID, from s, to s, fade in s, fade out s[, speed]), ...]):
# a speed under 1 plays it slower and lower, as a tape does.
# A name with `@` is one of several versions to choose from.
TAKES = {
    "bird": ("bird", 500, [("1670", 0.15, 1.48, 0.01, 0.08), ("1670", 1.52, 3.05, 0.01, 0.1), ("3087", 0.09, 3.2, 0.01, 0.15)]),
    "step.dirt@road": ("step.dirt", 40, [("1837", 0.525, 0.88, 0.003, 0.1)]),
    "step.dirt@grass": ("step.dirt", 90, [("0854", t - 0.22, t + 0.26, 0.09, 0.16) for t in (0.36, 5.13, 6.9, 10.59, 12.4, 14.34, 17.81, 23.16)]),
    "step.dirt@mud": ("step.dirt", 60, [("0495", t - 0.2, t + 0.25, 0.08, 0.14) for t in (1.38, 2.08, 2.72, 3.36, 4.72, 6.62, 7.24, 7.97)]),
    # (a landing on dirt plays with `step.dirt`, the same jump: lowered here, or the clip would be stacked on itself)
    "land": ("land", 35, [("1839", 0.84, 1.12, 0.01, 0.08), ("1837", 0.525, 0.88, 0.003, 0.1, 0.84), ("1836", 0.405, 0.68, 0.003, 0.08), ("1839", 0.84, 1.12, 0.01, 0.08, 0.86)]),
    "open.iron": ("open.iron", 60, [("0303", 0.0, 1.2, 0.03, 0.25)]),
    # (the gate's groan runs a second before it shuts: only its end is kept, so the clang falls as the door closes)
    "close.iron": ("close.iron", 50, [("2359", 0.85, 2.9, 0.04, 0.5)]),
    "open.hatch": ("open.hatch", 80, [("0539", t, t + 0.75, 0.05, 0.2) for t in (0.3, 10.65, 13.35, 16.1)]),
    "open.slide": ("open.slide", 60, [("1499", 0.09, 1.08, 0.02, 0.1)]),
    "open.shutter": ("open.shutter", 60, [("0046", 0.3, 0.72, 0.01, 0.1), ("0046", 4.02, 4.45, 0.01, 0.1)]),
    "close.shutter": ("close.shutter", 60, [("0046", 1.32, 1.95, 0.01, 0.12), ("0046", 4.81, 5.5, 0.01, 0.12)]),
    "open.window": ("open.window", 60, [("0039", 0.04, 1.5, 0.01, 0.15)]),
    "close.window": ("close.window", 60, [("0039", 3.36, 4.85, 0.02, 0.15)]),
    "open.cloth": ("open.cloth", 60, [("1788", 0.04, 0.58, 0.01, 0.08)]),
    "steam.chuff": ("steam.chuff", 60, [("3310", t - 0.14, t + 0.27, 0.06, 0.16) for t in (0.92, 2.48, 3.92, 5.76)]),
    "cable.sizzle": ("cable.sizzle", 100, [("0134", a, b, 0.002, 0.08) for a, b in ((4.03, 4.6), (8.9, 9.05), (9.35, 9.75), (21.2, 21.9))]),
}
# (row, low cut, source ID, from s, about to s, crossfade s)
LOOPS = {
    "steam.whistle": ("steam.whistle", 200, "0805", 26.0, 34.0, 0.8),
    "gear.whir": ("gear.whir", 60, "1115", 5.0, 15.0, 0.5),
    "wheel.churn": ("wheel.churn", 40, "2768", 10.0, 30.0, 1.5),
}


def s(t):
    return int(round(t * RATE))


def rms(x):
    return float(np.sqrt(np.mean(x * x)))


def loudest(y, w=0.1):
    """The mean loudness of its loudest `w` s: how loud a short sound is heard."""
    n = min(s(w), len(y))
    c = np.cumsum(np.concatenate(([0.0], y * y)))
    return float(np.sqrt((c[n:] - c[:-n]).max() / n))


def load(path, cut=None):
    rate, x = wavfile.read(path)
    assert rate == RATE and x.ndim == 1, f"{path}: decode it 48 kHz mono first"
    x = x / 32768.0 if x.dtype == np.int16 else x.astype(np.float64)
    return sosfiltfilt(butter(2, cut, "highpass", fs=RATE, output="sos"), x) if cut else x


def now(row, measure):
    files = glob.glob(os.path.join(glob.escape(NOW), f"{row}.[0-9].wav"))
    assert files, f"{row}: its present takes are not in {NOW}"
    return float(np.median([measure(load(f)) for f in files]))


def held(y, target, measure):
    """`y` as loud as `target`, its peaks rounded off (tanh) to stay under 0.95; quieter when that is not enough."""
    g = target / measure(y)
    if np.abs(y).max() * g > 0.95:
        # no more than 6 dB pushed into the rounding: past that a click turns into a crunch
        y = 0.95 * np.tanh(y * min(g, 1.9 / np.abs(y).max()) / 0.95)
        g = min(1.0, target / measure(y))
    return y * g


def write(name, y, want, measure, gain):
    wavfile.write(os.path.join(OUT, name), RATE, np.round(y * 32767).astype(np.int16))
    print(json.dumps({"file": name, "seconds": round(len(y) / RATE, 3), "peak_db": round(20 * np.log10(np.abs(y).max()), 1), "off_by_db": round(20 * np.log10(measure(y) * gain / want), 1)}))


for name, (row, cut, parts) in TAKES.items():
    want, gain, made = now(row, loudest), ROWS[row]["gain"], []
    for k, (src, a, b, fin, fout, *speed) in enumerate(parts):
        y = load(os.path.join(SRC, src + ".wav"), cut)[s(a):s(b)].copy()
        y[:s(fin)] *= np.sin(np.linspace(0, np.pi / 2, s(fin))) ** 2
        y[-s(fout):] *= np.cos(np.linspace(0, np.pi / 2, s(fout))) ** 2
        if speed:
            y = np.interp(np.arange(0, len(y) - 1, speed[0]), np.arange(len(y)), y)
        made.append(held(y, want / gain, loudest))
    # all takes as loud as the quietest: takes that jump in loudness are heard as a fault
    level = min(map(loudest, made))
    for k, y in enumerate(made):
        write(f"{name}.wav" if k == 0 else f"{name}.{k}.wav", y * (level / loudest(y)), want, loudest, gain)
for name, (row, cut, src, a, b, xf) in LOOPS.items():
    x = load(os.path.join(SRC, src + ".wav"), cut)
    a, f = s(a), s(xf)
    # the end is moved within half a second to where the loudness meets the start's
    e = min(range(s(b - 0.5), s(b + 0.5), s(0.01)), key=lambda e: abs(np.log(rms(x[e:e + f]) / rms(x[a:a + f]))))
    y, t = x[a:e].copy(), np.linspace(0, np.pi / 2, f)
    y[:f] = x[a:a + f] * np.sin(t) + x[e:e + f] * np.cos(t)
    want, gain = now(row, rms), ROWS[row]["gain"]
    write(f"{name}.wav", held(y, want / gain, rms), want, rms, gain)
