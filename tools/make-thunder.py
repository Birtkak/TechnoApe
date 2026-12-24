"""Makes the takes of a close lightning strike (`thunder.near`) from how thunder comes about: `python3 tools/make-thunder.py [out folder]`.

A bolt is a crooked line hundreds of metres long. Every metre or so of it bangs at the same moment, and what is nearer is heard
first: a stretch that lies across the line of sight arrives all at once (a clap), one that runs away arrives drawn out (a roll).
Each return stroke sends the same line off again some 50 ms later, side branches tear just before, and the clouds and the ground
throw it back for seconds. No recording is used, so there is no licence to keep. Needs numpy and scipy.
"""
import sys
import wave

import numpy as np
from scipy.signal import butter, fftconvolve, sosfilt

RATE, SOUND, LONG = 48000, 340.0, 5.0
N = int(RATE * LONG)
# how far each take's bolt passes, m, and its return strokes
TAKES = [(35, 3), (60, 2), (90, 4), (50, 1), (130, 3), (75, 2)]


def line(rng, start, way, long, step=1.5, bend=0.35):
    """A crooked line's points: kinks at every scale, still going its own way."""
    n = int(long / step)
    turn = np.zeros((n, 3))
    for scale in (1, 4, 16, 64):
        k = rng.normal(size=(n // scale + 2, 3)) * bend
        turn += np.repeat(k, scale, axis=0)[:n]
    d = way + turn
    return start + np.cumsum(d / np.linalg.norm(d, axis=1)[:, None] * step, axis=0)


def bang(ms):
    """The pressure of one stretch: up at once, down through zero, back (an N-wave)."""
    n = max(int(RATE * ms / 1000), 4)
    return np.concatenate([np.linspace(1, -1, n), -np.exp(-np.arange(n) / (n / 5))])


def heard(points, strength, ms, at=0.0):
    """All stretches as they arrive, the far ones duller."""
    out = np.zeros(N)
    far = np.linalg.norm(points, axis=1)
    when = at + far / SOUND
    for lo, hi, dull in ((0, 90, 16000), (90, 180, 7000), (180, 330, 3000), (330, 1e9, 1300)):
        m = (far >= lo) & (far < hi) & (when < LONG - 0.1)
        hits = np.zeros(N)
        np.add.at(hits, (when[m] * RATE).astype(int), (strength[m] / far[m]))
        wav = fftconvolve(hits, bang(ms * (1 + lo / 200)))[:N]
        out += sosfilt(butter(1, dull, fs=RATE, output='sos'), wav)
    return out


def take(seed, near, strokes):
    rng = np.random.default_rng(seed)
    side = rng.uniform(0, 2 * np.pi)
    foot = np.array([near * np.cos(side), near * np.sin(side), -60.0])
    bolt = line(rng, foot, np.array([rng.normal() * 0.5, rng.normal() * 0.5, 1.0]), 900)
    loud = np.abs(rng.normal(1, 0.5, len(bolt)))
    out = np.zeros(N)
    at = 0.0
    for k in range(strokes):
        out += heard(bolt, loud * (1.0 if k == 0 else rng.uniform(0.35, 0.8)), 1.3, at)
        at += rng.uniform(0.035, 0.09)
    # the branches: short, thin, tearing
    for _ in range(9):
        p = bolt[rng.integers(5, 160)]
        b = line(rng, p, rng.normal(size=3), rng.uniform(25, 110), 0.5, 0.6)
        out += heard(b, np.abs(rng.normal(0.3, 0.2, len(b))), 0.3)
    first = int(np.argmax(np.abs(out) > np.abs(out).max() * 0.15))
    out = np.roll(out, -max(first - RATE // 40, 0))
    first = max(first - RATE // 40, 0)
    out[N - first:] = 0
    # thrown back by cloud and ground, darker the longer it goes
    t = np.arange(N) / RATE
    tail = np.zeros(N)
    # (it rolls: every few tenths of a second another part of the sky answers)
    swell = np.full(N, 0.12)
    for _ in range(9):
        since = t - rng.uniform(0.15, 3.6)
        swell += rng.uniform(0.4, 1.0) * np.where(since > 0, np.minimum(since / 0.03, 1) * np.exp(-since / rng.uniform(0.08, 0.25)), 0)
    for hz, s, g in ((3500, 0.7, 0.9), (1300, 1.6, 1.0), (260, 3.0, 0.9)):
        n = sosfilt(butter(2, hz, fs=RATE, output='sos'), rng.normal(size=N))
        tail += g * n / n.std() * swell * np.exp(-3 * t / s) * np.minimum(t / 0.05, 1)
    back = fftconvolve(out, tail)[:N]
    out = out / np.abs(out).max() + 0.38 * back / np.abs(back).max()
    out = sosfilt(butter(2, 28, 'high', fs=RATE, output='sos'), out)
    # the ear and the air both flatten a bang that near: bring the roll up under the crack
    env = np.sqrt(sosfilt(butter(1, 12, fs=RATE, output='sos'), out ** 2).clip(1e-9))
    out = np.tanh(1.6 * out / (env / env.max()) ** 0.25 / np.abs(out).max())
    # (the crack well over its own roll: in a storm the next bolt comes before this one is done)
    out *= 0.3 + 0.7 * np.exp(-np.maximum(t - 0.12, 0) / 0.4)
    # the thump in the chest: the air pushed aside, 75 Hz falling to 34
    since = np.maximum(t - 0.026, 0)
    hz = 34 + 41 * np.exp(-since / 0.12)
    push = np.sin(2 * np.pi * np.cumsum(hz * (since > 0)) / RATE) * np.minimum(since / 0.008, 1) * np.exp(-since / 0.32)
    out = out / np.abs(out).max() + 0.32 * (60 / near) ** 0.3 * push
    out *= np.minimum((LONG - t) / 1.2, 1)
    return out / np.abs(out).max() * 0.98


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else 'data/sounds'
    for k, (near, strokes) in enumerate(TAKES):
        x = take(1200 + k, near, strokes)
        with wave.open(f"{out}/thunder.near{'.%d' % k if k else ''}.wav", 'wb') as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
            w.writeframes((x * 32767).round().astype('<i2').tobytes())


if __name__ == '__main__':
    main()
