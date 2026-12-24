"""Cuts the takes of a close lightning strike (`thunder.near`) from recordings: `python3 tools/cut-thunder.py <recordings> [out folder]`.

The recordings (where from: data/sounds/credits.toml) are kept out of git, in samples/sounds/thunder/. `single-lightning-bolt.wav` is
data/sounds/thunder.wav. Each take starts just before its crack and fades out over its own roll. Needs ffmpeg, numpy and scipy.
"""
import subprocess
import sys
import wave

import numpy as np
from scipy.signal import butter, sosfilt

RATE = 48000
HEAD = int(0.4 * RATE)
# from Hz, to Hz, dB against the whole
BANDS = [(30, 120, -6), (120, 500, -3), (500, 2000, -5), (2000, 9000, -12)]
# the recording, where the strike starts and how long the take is, s
TAKES = [
    ('lightning-strike-summer-storm.ogg', 0.11, 2.3),
    ('single-lightning-bolt.wav', 0.0, 5.5),
    ('single-lightning-bolt.wav', 2.22, 5.5),
    ('single-lightning-bolt.wav', 1.10, 4.5),
]


def read(path):
    raw = subprocess.run(['ffmpeg', '-loglevel', 'error', '-i', path, '-ac', '1', '-ar', str(RATE), '-f', 'f32le', '-'], capture_output=True, check=True)
    return np.frombuffer(raw.stdout, '<f4').astype(float)


def take(x, start, long):
    x = x[int(start * RATE):int((start + long) * RATE)].copy()
    x = sosfilt(butter(2, 28, 'high', fs=RATE, output='sos'), x)
    # as bright as a bolt that near: each band of the strike's first 0.4 s to its place, by 12 dB at most
    y = np.zeros(len(x))
    for lo, hi, db in BANDS:
        b = sosfilt(butter(2, [lo, hi], 'band', fs=RATE, output='sos'), x)
        y += b * 10 ** (np.clip(db - 20 * np.log10(b[:HEAD].std() / x[:HEAD].std()), -12, 12) / 20)
    # the same loudness each, the highest points bent and not cut
    x = np.tanh(y * 0.4 / y[:HEAD].std())
    t = np.arange(len(x)) / RATE
    long = len(x) / RATE
    # (the crack over its own roll: in a storm the next bolt comes before this one is done)
    x *= 0.3 + 0.7 * np.exp(-np.maximum(t - 0.4, 0) / 0.6)
    return x * np.minimum(t / 0.002, 1) * np.minimum((long - t) / (long * 0.3), 1)


def main():
    source, out = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else 'data/sounds'
    for k, (name, start, long) in enumerate(TAKES):
        x = take(read(f'{source}/{name}'), start, long)
        with wave.open(f"{out}/thunder.near{'.%d' % k if k else ''}.wav", 'wb') as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
            w.writeframes((x / np.abs(x).max() * 0.98 * 32767).round().astype('<i2').tobytes())


if __name__ == '__main__':
    main()
