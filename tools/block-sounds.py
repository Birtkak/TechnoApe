#!/usr/bin/env python3
"""Make the break and place sounds of the blocks by what happens in them: a blow rings a body's modes, and the debris is many
small blows of its own, scattered in time.

    python -I tools/block-sounds.py <folder to write to> [real|soft|heavy ...]

Writes <folder>/<style>/dig.<material>.wav, .1.wav ... and place.<material>...: takes the game plays as recordings of those rows
(data/sounds/). Every file's loudest sample is 0.9; how loud a row plays is its `gain` in data/sounds.toml.
Styles: real (the full event with its debris), soft (short, round, little debris), heavy (deep and weighty, long debris), and
wood's own (knock, hollow, snap) and metal's own (dull, clank, hum), which are made for that material alone.
Style `picked` writes the developer's picks (PICKS) straight into <folder>, which is data/sounds for the game."""
import sys
import wave
import zlib
from pathlib import Path

import numpy as np

RATE = 48000
TAKES = {"dig": 5, "place": 4}
# weight: the low blow; bright: the shift of everything above it; debris: how much falls; tail: how long it all lasts
STYLES = {
    "real": dict(weight=0.5, bright=1.0, debris=1.0, tail=1.0, top=14000),
    "soft": dict(weight=0.33, bright=0.72, debris=0.35, tail=0.6, top=5000),
    "heavy": dict(weight=0.95, bright=0.8, debris=0.9, tail=1.35, top=8500),
    # wood's and metal's own, all near `soft`, which most picks are
    "knock": dict(weight=0.35, bright=0.75, debris=0.35, tail=0.7, top=3800),
    "hollow": dict(weight=0.45, bright=0.85, debris=0.3, tail=0.8, top=2800),
    "snap": dict(weight=0.35, bright=0.72, debris=0.5, tail=0.65, top=4500),
    "dull": dict(weight=0.5, bright=0.72, debris=0.3, tail=0.6, top=3000),
    "clank": dict(weight=0.4, bright=0.7, debris=0.35, tail=0.65, top=3800),
    "hum": dict(weight=0.4, bright=0.72, debris=0.3, tail=1.0, top=2600),
}
# the developer's picks by ear, 2026-12-22
PICKS = {"stone": "soft", "dirt": "soft", "grass": "soft", "gravel": "soft", "dust": "real", "plant": "soft", "glass": "real", "wood": "hollow", "metal": "hum"}


class Take:
    """One sound being built: `buf` is added to by blows, puffs and scatters."""

    def __init__(self, seed, style):
        self.r = np.random.default_rng(seed)
        self.s = STYLES[style]
        self.buf = np.zeros(int(RATE * 1.6))

    def add(self, at, x):
        i = int(at * RATE)
        x = x[: max(0, len(self.buf) - i)]
        self.buf[i : i + len(x)] += x

    def band(self, n, lo, hi, slope=0.0):
        """`n` samples of noise from `lo` to `hi` Hz with soft edges, falling `slope` dB an octave; rms 1."""
        m = 2 * n
        f = np.maximum(np.fft.rfftfreq(m, 1 / RATE), 1)
        shape = 1 / np.sqrt((1 + (lo / f) ** 6) * (1 + (f / hi) ** 6)) * (f / lo) ** (-slope / 6.02)
        x = np.fft.irfft(np.fft.rfft(self.r.normal(size=m)) * shape, m)[:n]
        return x / np.sqrt(np.mean(x**2))

    def puff(self, at, lo, hi, attack, decay, gain, slope=3.0, grit=0.0):
        """A burst of noise; `grit` breaks it into grains (0 smooth, 1 all crackle)."""
        b, decay = self.s["bright"], decay * self.s["tail"]
        n = int(RATE * (attack + decay * 1.3))
        t = np.arange(n) / RATE
        env = np.minimum(1, t / attack) * np.exp(-np.maximum(0, t - attack) * 6.9 / decay)
        x = self.band(n, lo * b, hi * b, slope)
        if grit:
            # grains 1 to 4 ms long, unevenly strong
            g = np.repeat(self.r.exponential(size=n // 72 + 2) ** 1.6, 72)[:n]
            g = np.convolve(g, np.hanning(96) / 48, "same")
            x = x * (1 - grit + grit * g)
        self.add(at, gain * x * env)

    def thump(self, at, hz, decay, gain):
        """The weight of the thing: a low tone that sinks as it dies, with an eased start."""
        n = int(RATE * decay * 1.3)
        t = np.arange(n) / RATE
        f = hz * self.r.uniform(0.93, 1.07) * (1 + 0.9 * np.exp(-t / 0.012))
        env = np.minimum(1, t / 0.0025) * np.exp(-t * 6.9 / decay)
        self.add(at, gain * self.s["weight"] * np.sin(2 * np.pi * np.cumsum(f) / RATE) * env)

    def ring(self, at, modes, decay, gain, hard=0.0006, damp=0.7, stray=0.04):
        """A blow on a body: its `modes` (Hz) ring, the high ones shorter (`damp`); `hard` is how long the blow touches (s), and
        a longer touch leaves the high modes still."""
        modes = np.asarray(modes) * self.s["bright"] ** 0.5 * self.r.uniform(1 - stray, 1 + stray, len(modes))
        modes = modes[modes < 17000]
        falls = decay * self.s["tail"] * (modes / modes.min()) ** -damp
        n = int(RATE * min(1.5, falls.max() * 1.2 + 0.005))
        t = np.arange(n) / RATE
        amp = self.r.uniform(0.4, 1, len(modes)) / (1 + (modes * hard * 0.45) ** 2)
        x = np.zeros(n)
        for f, d, a in zip(modes, falls, amp):
            x += a * np.exp(-t * 6.9 / d) * np.sin(2 * np.pi * f * t)
        x *= np.minimum(1, t / 0.0004)
        self.add(at, gain * x / max(1e-9, np.abs(x).max()))

    def scatter(self, start, span, count, one, early=2.0):
        """`count` small blows over `span` seconds, thinning out: `one(at, size)`, size 0..1, mostly small."""
        span *= min(1, 0.4 + 0.6 * self.s["debris"])  # few pieces fall close together, or the last is a stray click
        for u in self.r.uniform(size=max(1, round(count * self.s["debris"]))):
            size = self.r.uniform() ** 2.5
            one(start + span * self.s["tail"] * u**early, size * (1 - 0.6 * u))

    def pebble(self, at, size, lo=900, hi=4500, gain=0.3, decay=0.022):
        """A chip of stone landing: bigger is lower and louder."""
        f = hi * (lo / hi) ** size * self.r.uniform(0.8, 1.25)
        self.ring(at, f * np.array([1, 1.53, 2.31, 3.17]), decay * (0.6 + size), gain * (0.12 + size), hard=0.0002, stray=0.08)

    def done(self):
        """High-passed under 45 Hz, rolled off at the style's top, its quick peaks rounded, cut where it is over, ends eased."""
        x = self.buf
        f = np.maximum(np.fft.rfftfreq(2 * len(x), 1 / RATE), 1)
        x = np.fft.irfft(np.fft.rfft(x, 2 * len(x)) / np.sqrt((1 + (45 / f) ** 4) * (1 + (f / self.s["top"]) ** 4)))[: len(x)]
        x = np.tanh(1.6 * x / np.abs(x).max())
        loud = np.flatnonzero(np.abs(x) > 0.004)
        x = x[: min(len(x), loud[-1] + 480)]
        fade = min(len(x) // 3, 1200)
        x[-fade:] *= np.cos(np.linspace(0, np.pi / 2, fade)) ** 2
        x[:16] *= np.linspace(0, 1, 16)
        return 0.9 * x / np.abs(x).max()


STONE = np.array([410, 760, 1130, 1690, 2380, 3240, 4400, 5900])
PLANK = np.array([172, 318, 495, 742, 1010, 1420, 1930, 2650])
PLATE = np.array([311, 512, 843, 1127, 1490, 1933, 2417, 3121, 3889, 4730, 6110])
PANE = np.array([1240, 2130, 3190, 4480, 6020, 7900, 10100])


def dig_stone(k):
    r = k.r
    k.thump(0, 105, 0.13, 0.75)
    # the crack: a few breaks running through it, one after the other
    at = 0.0
    for g in (1.0, 0.7, 0.5, 0.35):
        k.puff(at, 900, 7500, 0.0005, 0.03, 0.34 * g, slope=3)
        k.ring(at, STONE, 0.06, 0.55 * g, hard=0.0003, stray=0.12)
        at += r.uniform(0.007, 0.022)
    k.puff(0.012, 250, 1800, 0.004, 0.2, 0.17, slope=4, grit=0.7)
    k.scatter(0.05, 0.42, 26, k.pebble)


def place_stone(k):
    r = k.r
    # an edge down, then the face
    k.ring(0, STONE * 0.9, 0.04, 0.3, hard=0.0005)
    at = r.uniform(0.016, 0.028)
    k.thump(at, 118, 0.11, 0.9)
    k.ring(at, STONE * 0.72, 0.06, 0.75, hard=0.0007)
    k.puff(at, 400, 3000, 0.001, 0.035, 0.16)
    k.puff(at + 0.012, 1200, 5000, 0.01, 0.07, 0.03, grit=0.8)


def clod(k, at, size):
    k.puff(at, 170, 700 + 900 * (1 - size), 0.003, 0.03 + 0.04 * size, 0.05 + 0.2 * size, slope=4)


def dig_dirt(k):
    k.thump(0, 82, 0.12, 0.7)
    k.puff(0, 130, 1500, 0.004, 0.13, 0.36, slope=5, grit=0.45)
    k.puff(0.02, 700, 3800, 0.008, 0.16, 0.07, slope=4, grit=0.9)
    k.scatter(0.05, 0.3, 15, lambda at, z: clod(k, at, z))


def place_dirt(k):
    k.thump(0, 88, 0.11, 0.95)
    k.puff(0, 120, 900, 0.005, 0.085, 0.36, slope=5, grit=0.3)
    k.puff(0.015, 500, 2600, 0.008, 0.07, 0.05, slope=4, grit=0.9)


def blades(k, at, span, count, gain):
    """Fibres tearing: many tiny ticks."""
    k.scatter(at, span, count, lambda a, z: k.puff(a, 1500, 7500, 0.0006, 0.006 + 0.014 * z, gain * (0.25 + z), slope=2), early=1.3)


def dig_grass(k):
    blades(k, 0, 0.13, 38, 0.15)
    k.puff(0, 1200, 6500, 0.02, 0.15, 0.06, slope=3, grit=0.8)
    k.thump(0.02, 84, 0.11, 0.6)
    k.puff(0.02, 130, 1200, 0.005, 0.13, 0.3, slope=5, grit=0.45)
    k.scatter(0.07, 0.25, 9, lambda at, z: clod(k, at, z))


def place_grass(k):
    k.thump(0, 88, 0.1, 0.65)
    k.puff(0, 120, 900, 0.005, 0.08, 0.3, slope=5, grit=0.3)
    blades(k, 0.004, 0.09, 24, 0.2)


def dig_plant(k):
    r = k.r
    k.puff(0, 1100, 6000, 0.018, 0.17, 0.12, slope=2, grit=0.85)
    blades(k, 0, 0.2, 45, 0.16)
    # the stem goes
    at = r.uniform(0.03, 0.05)
    k.ring(at, np.array([680, 1240, 2050, 3300]), 0.022, 0.55, hard=0.0002, stray=0.1)
    k.puff(at, 900, 6000, 0.0005, 0.014, 0.25)
    k.puff(0.12, 1300, 5000, 0.03, 0.16, 0.06, slope=3, grit=0.9)


def place_plant(k):
    k.puff(0, 900, 5000, 0.014, 0.11, 0.12, slope=3, grit=0.8)
    blades(k, 0, 0.1, 22, 0.11)
    k.puff(0.01, 140, 700, 0.006, 0.06, 0.16, slope=5)


def dig_metal(k):
    r = k.r
    k.thump(0, 120, 0.09, 0.5)
    k.puff(0, 1500, 9000, 0.0004, 0.018, 0.22)
    # two plates a little apart, so it beats and does not sing one note
    k.ring(0, PLATE, 0.42, 0.6, hard=0.00025, damp=0.5, stray=0.05)
    k.ring(0.003, PLATE * 1.19, 0.3, 0.4, hard=0.00025, damp=0.5, stray=0.05)
    at = r.uniform(0.05, 0.08)
    k.scatter(at, 0.3, 6, lambda a, z: k.ring(a, PLATE[3:] * (2.0 - z), 0.1, 0.05 + 0.2 * z, hard=0.0002, stray=0.1))


def place_metal(k):
    r = k.r
    k.ring(0, PLATE * 0.95, 0.09, 0.25, hard=0.0004)
    at = r.uniform(0.014, 0.024)
    k.thump(at, 108, 0.1, 0.6)
    k.ring(at, PLATE * 0.95, 0.26, 0.7, hard=0.0003, damp=0.75)
    k.puff(at, 700, 4000, 0.0006, 0.02, 0.12)


def shard(k, at, size):
    k.ring(at, k.r.uniform(1900, 5200) * (1.25 - 0.5 * size) * np.array([1, 1.62, 2.41, 3.3]), 0.05 + 0.09 * size, 0.05 + 0.24 * size, hard=0.0001, stray=0.08, damp=0.6)


def dig_glass(k):
    k.puff(0, 2200, 12000, 0.0003, 0.028, 0.32, slope=1)
    k.ring(0, PANE, 0.075, 0.55, hard=0.0001, stray=0.08)
    k.thump(0, 170, 0.05, 0.3)
    k.puff(0.012, 3000, 11000, 0.004, 0.12, 0.07, slope=1, grit=0.9)
    k.scatter(0.012, 0.38, 32, lambda at, z: shard(k, at, z), early=1.7)


def place_glass(k):
    r = k.r
    k.ring(0, PANE * 0.85, 0.05, 0.3, hard=0.0002)
    at = r.uniform(0.018, 0.03)
    k.ring(at, PANE * 0.62, 0.075, 0.6, hard=0.0003, damp=0.9)
    k.thump(at, 150, 0.07, 0.6)


def dig_dust(k):
    k.thump(0, 72, 0.1, 0.5)
    k.puff(0, 150, 1100, 0.008, 0.16, 0.3, slope=4, grit=0.15)
    k.puff(0.012, 700, 4200, 0.022, 0.26, 0.08, slope=4, grit=0.35)


def place_dust(k):
    k.thump(0, 78, 0.1, 0.75)
    k.puff(0, 130, 850, 0.008, 0.1, 0.3, slope=5, grit=0.1)
    k.puff(0.01, 700, 3200, 0.016, 0.11, 0.05, slope=4, grit=0.3)


def dig_wood(k):
    r = k.r
    k.thump(0, 112, 0.1, 0.6)
    at = 0.0
    # the grain gives in jerks, then lets go
    for g in (0.75, 0.5, 1.0):
        k.ring(at, PLANK * 1.25, 0.085, 0.6 * g, hard=0.0004, stray=0.1)
        k.puff(at, 700, 5500, 0.0004, 0.016, 0.24 * g)
        at += r.uniform(0.014, 0.034)
    k.scatter(0.01, 0.17, 24, lambda a, z: k.puff(a, 1100, 5500, 0.0004, 0.004 + 0.008 * z, 0.06 + 0.2 * z, slope=2), early=1.4)
    k.scatter(0.12, 0.26, 4, lambda a, z: k.ring(a, PLANK * (2.6 - z), 0.045, 0.06 + 0.2 * z, hard=0.0004, stray=0.1))


def place_wood(k):
    r = k.r
    k.ring(0, PLANK * 1.35, 0.045, 0.28, hard=0.0006)
    at = r.uniform(0.016, 0.026)
    k.ring(at, PLANK * 1.3, 0.105, 0.85, hard=0.0007, damp=0.7)
    k.thump(at, 124, 0.09, 0.6)
    k.puff(at, 400, 2200, 0.0008, 0.02, 0.1)


def dig_gravel(k):
    k.thump(0, 92, 0.1, 0.5)
    k.puff(0, 300, 3500, 0.004, 0.13, 0.15, slope=3, grit=0.9)
    k.scatter(0, 0.36, 62, lambda at, z: k.pebble(at, z, 700, 3600, 0.34, 0.017), early=1.6)


def place_gravel(k):
    k.thump(0, 98, 0.1, 0.8)
    k.puff(0, 250, 2400, 0.004, 0.08, 0.15, slope=4, grit=0.9)
    k.scatter(0, 0.15, 28, lambda at, z: k.pebble(at, z, 600, 2800, 0.3, 0.017), early=1.5)


def dig_wood_knock(k):
    # a dry stick struck, then a small split
    k.ring(0, PLANK * 2.0, 0.075, 0.9, hard=0.0005, damp=0.5)
    k.thump(0, 150, 0.06, 0.6)
    k.scatter(0.02, 0.12, 14, lambda a, z: k.ring(a, PLANK * (4.2 - z), 0.02, 0.05 + 0.2 * z, hard=0.0003, stray=0.12), early=1.3)


def place_wood_knock(k):
    k.ring(0, PLANK * 1.9, 0.07, 0.9, hard=0.0007, damp=0.6)
    k.thump(0, 150, 0.06, 0.6)


HOLLOW = np.array([236, 402, 655, 1180, 1790])


def dig_wood_hollow(k):
    # a log: the air in it answers the blow
    k.ring(0, HOLLOW, 0.17, 0.9, hard=0.0012, damp=0.8)
    k.thump(0, 118, 0.08, 0.6)
    k.ring(k.r.uniform(0.045, 0.07), HOLLOW * 1.3, 0.1, 0.45, hard=0.001, damp=0.8, stray=0.08)
    k.scatter(0.04, 0.16, 10, lambda a, z: k.puff(a, 700, 2600, 0.0006, 0.006 + 0.01 * z, 0.05 + 0.12 * z, slope=3))


def place_wood_hollow(k):
    k.ring(0, HOLLOW * 0.95, 0.14, 0.9, hard=0.0015, damp=0.9)
    k.thump(0, 118, 0.07, 0.5)


def dig_wood_snap(k):
    # a stick breaking in the hands: two soft cracks and a little splinter
    at = k.r.uniform(0.03, 0.05)
    k.ring(0, PLANK * 1.7, 0.06, 0.55, hard=0.0006, damp=0.5, stray=0.08)
    k.ring(at, PLANK * 2.1, 0.07, 0.9, hard=0.0005, damp=0.5, stray=0.08)
    k.puff(at, 700, 4000, 0.0008, 0.018, 0.16)
    k.thump(at, 135, 0.07, 0.7)
    k.scatter(0, 0.14, 34, lambda a, z: k.puff(a, 1100, 4500, 0.0005, 0.004 + 0.008 * z, 0.04 + 0.14 * z, slope=3), early=1.4)


def place_wood_snap(k):
    # two boards meeting flat
    k.ring(0, PLANK * 1.6, 0.05, 0.4, hard=0.0008, damp=0.6)
    k.ring(k.r.uniform(0.014, 0.022), PLANK * 1.8, 0.06, 0.8, hard=0.0007, damp=0.6)
    k.thump(0.016, 135, 0.07, 0.7)


def dig_metal_dull(k):
    # a thick block: a clunk that is over at once
    k.thump(0, 125, 0.09, 0.8)
    k.ring(0, PLATE * 1.1, 0.11, 0.8, hard=0.0006, damp=0.5)
    k.ring(k.r.uniform(0.04, 0.06), PLATE * 1.35, 0.08, 0.35, hard=0.0006, damp=0.5, stray=0.08)


def place_metal_dull(k):
    k.thump(0, 120, 0.09, 0.9)
    k.ring(0, PLATE, 0.09, 0.8, hard=0.0008, damp=0.5)


def dig_metal_clank(k):
    # two pieces knocking together, muffled by their own weight
    at = k.r.uniform(0.028, 0.045)
    k.ring(0, PLATE[2:], 0.16, 0.8, hard=0.0003, damp=0.45, stray=0.06)
    k.ring(at, PLATE[2:] * 1.17, 0.2, 0.6, hard=0.0003, damp=0.45, stray=0.06)
    k.ring(at + k.r.uniform(0.05, 0.07), PLATE[2:] * 1.08, 0.12, 0.25, hard=0.0003, damp=0.45, stray=0.06)
    k.thump(0, 140, 0.07, 0.7)


def place_metal_clank(k):
    k.ring(0, PLATE[2:] * 0.9, 0.12, 0.8, hard=0.0004, damp=0.45)
    k.ring(k.r.uniform(0.02, 0.035), PLATE[2:] * 1.05, 0.1, 0.4, hard=0.0004, damp=0.45)
    k.thump(0, 130, 0.07, 0.8)


HUM = np.array([262, 415, 688, 1015, 1530])


def dig_metal_hum(k):
    # struck with something padded: it answers low and round
    k.ring(0, HUM, 0.26, 0.9, hard=0.0016, damp=0.6, stray=0.03)
    k.ring(0.002, HUM * 1.12, 0.18, 0.4, hard=0.0016, damp=0.6, stray=0.03)
    k.thump(0, 115, 0.08, 0.7)
    k.puff(0, 500, 2600, 0.0012, 0.02, 0.08)


def place_metal_hum(k):
    k.ring(0, HUM * 0.92, 0.15, 0.9, hard=0.002, damp=0.7, stray=0.03)
    k.thump(0, 110, 0.08, 0.8)


MAKERS = {n.replace("_", "."): f for n, f in list(globals().items()) if n.startswith(("dig_", "place_"))}


def takes(row, style):
    """The row's takes in a style; the same every run."""
    out = []
    for n in range(TAKES[row.split(".")[0]]):
        k = Take(zlib.crc32(f"{row} {n}".encode()), style)
        MAKERS.get(f"{row}.{style}", MAKERS[row])(k)
        out.append(k.done())
    return out


def write(p, x):
    with wave.open(str(p), "wb") as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
        w.writeframes((np.clip(x, -1, 1) * 32767).astype("<i2").tobytes())


if __name__ == "__main__":
    out = Path(sys.argv[1])
    for style in sys.argv[2:] or STYLES:
        folder = out if style == "picked" else out / style
        folder.mkdir(parents=True, exist_ok=True)
        rows = [r for r in MAKERS if r.count(".") == 1]
        if style == "picked":
            rows = [r for r in rows if r.split(".")[1] in PICKS]
        elif own := {k.split(".")[1] for k in MAKERS if k.endswith("." + style)}:
            rows = [r for r in rows if r.split(".")[1] in own]
        for row in rows:
            for n, x in enumerate(takes(row, PICKS[row.split(".")[1]] if style == "picked" else style)):
                assert np.isfinite(x).all() and 0.03 < len(x) / RATE < 1.5 and abs(x[-1]) < 1e-3, (row, style, n)
                write(folder / (f"{row}.{n}.wav" if n else f"{row}.wav"), x)
