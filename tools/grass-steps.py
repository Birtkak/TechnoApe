#!/usr/bin/env python3
"""Make the grass steps soft (ADR 0454): the takes cut-sounds.py cuts from a recording of dry leaves knock like an empty box, as
nearly all of them lies at 400 to 3000 Hz and nothing under it. Run once on fresh takes; a second run would dull them.

    python -I tools/grass-steps.py <folder with step.grass*.wav> [<folder to write to>]

Each take: its clicks held down, the box taken out (500 to 1800 Hz), the hiss over 9 kHz rolled off, and a foot's weight on soft
ground put under it (a puff of noise at 70 to 240 Hz); every take as loud as the mean of them was."""
import sys
import wave
from pathlib import Path

import numpy as np

RATE = 48000


def read(p):
    with wave.open(str(p)) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (RATE, 1, 2), p
        return np.frombuffer(w.readframes(w.getnframes()), "<i2") / 32768


def write(p, x):
    with wave.open(str(p), "wb") as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
        w.writeframes((np.clip(x, -1, 1) * 32767).astype("<i2").tobytes())


def eq(x, points):
    """`x` through a curve of (Hz, dB), straight between its points by octaves."""
    n = len(x) * 2
    f = np.fft.rfftfreq(n, 1 / RATE)
    hz, db = zip(*points)
    return np.fft.irfft(np.fft.rfft(x, n) * 10 ** (np.interp(np.log2(np.maximum(f, 1)), np.log2(hz), db) / 20), n)[: len(x)]


def smooth(x, ms):
    k = np.hanning(max(3, int(RATE * ms / 1000)))
    return np.convolve(x, k / k.sum(), "same")


def rms(x):
    return np.sqrt(np.mean(x**2))


def soft(x, seed):
    x = eq(x, [(1, -40), (60, -12), (150, 0), (350, -3), (600, -11), (1300, -11), (2400, -2), (4000, 2), (7000, 0), (10000, -8), (16000, -24)])
    env = np.sqrt(smooth(x**2, 3)) + 1e-9
    roof = 2.2 * rms(x)
    x = x * smooth(np.minimum(1, roof / env), 2)
    # the weight: where the step is loudest
    at = max(0, int(np.argmax(smooth(x**2, 30))) - int(0.02 * RATE))
    t = np.maximum(0, np.arange(len(x)) - at) / RATE
    puff = eq(np.random.default_rng(seed).normal(size=len(x)), [(1, -60), (50, -18), (80, 0), (190, 0), (300, -14), (600, -50), (20000, -80)])
    puff = puff * (t > 0) * np.minimum(1, t / 0.012) * np.exp(-t / 0.055)
    x = x + puff * 0.6 * rms(x) / rms(puff)
    edge = np.minimum(1, np.minimum(np.arange(len(x)), np.arange(len(x))[::-1]) / (0.006 * RATE))
    return x * edge


def shape(x):
    """Share of the power under 300 Hz, in the box (500 to 1800), and over 2 kHz; the peak over the mean."""
    p, f = np.abs(np.fft.rfft(x)) ** 2, np.fft.rfftfreq(len(x), 1 / RATE)
    share = lambda a, b: p[(f >= a) & (f < b)].sum() / p.sum()
    return f"low {share(0, 300):.2f}  box {share(500, 1800):.2f}  high {share(2000, 24000):.2f}  peak/rms {np.abs(x).max() / rms(x):.1f}  rms {rms(x):.3f}"


if __name__ == "__main__":
    src = Path(sys.argv[1])
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else src
    takes = [(p, read(p)) for p in sorted(src.glob("step.grass*.wav"))]
    made = [(p, x, soft(x, k)) for k, (p, x) in enumerate(takes)]
    level = min(np.mean([rms(x) for _, x in takes]), *(0.95 * rms(y) / np.abs(y).max() for _, _, y in made))
    for p, x, y in made:
        y = y * level / rms(y)
        write(out / p.name, y)
        print(f"{p.name}\n   was {shape(x)}\n   now {shape(y)}")
