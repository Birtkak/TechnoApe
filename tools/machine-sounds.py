"""Makes the voices of the machines, loops of recordings: `python3 tools/machine-sounds.py <recordings> [out folder] [row]`.

The recordings are CC0, from the npm package game-sound-effects 0.2.6 (public/sounds, one flat folder here; what each voice
is made of stands in data/sounds/credits.toml) and kept out of git. A voice is a list of layers over one round of the loop: `bed`
lays a steady stretch of a recording round it, `hits` sets single strikes on it. Everything wraps, so no seam is heard
(tools/sound-seams.py checks it); how loud each one is in the game is its row's `mix` (tools/soundcheck measures it).
Needs ffmpeg, numpy and scipy.
"""
import subprocess
import sys
import wave

import numpy as np
from scipy.signal import butter, resample_poly, sosfilt

RATE = 48000
FADE = 0.35


class Voice:
    """One round of a loop of `secs` seconds, from the recordings in `src`; its chances by `seed`."""

    def __init__(self, src, secs, seed):
        self.src, self.n = src, int(secs * RATE)
        self.rnd = np.random.default_rng(seed)
        self.out = np.zeros(self.n)

    def read(self, name, start=0.0, long=None, pitch=1.0):
        """A recording's stretch, `pitch` times as high (and as quick)."""
        raw = subprocess.run(['ffmpeg', '-loglevel', 'error', '-i', f'{self.src}/{name}.mp3', '-ac', '1', '-ar', str(RATE), '-f', 'f32le', '-'], capture_output=True, check=True)
        x = np.frombuffer(raw.stdout, '<f4').astype(float)
        x = x[int(start * RATE):][:int(long * RATE) if long else None]
        return resample_poly(x, 100, round(100 * pitch)) if pitch != 1.0 else x

    def bed(self, name, gain, start=0.2, long=None, pitch=1.0, low=None, high=None, beat=None):
        """A steady stretch round the whole loop, laid over itself as often as it takes. `low`, `high`: the band kept, Hz.
        `beat`: (times a round, depth) of a swell."""
        x = band(self.read(name, start, long, pitch), low, high)
        f = int(min(FADE * RATE, len(x) // 3))
        # (the ends' fades add up to the same loudness: two stretches of noise, not of one wave)
        up = np.sin(np.linspace(0, np.pi / 2, f))
        laps = max(1, int(np.ceil(self.n / (len(x) - f))))
        step = self.n // laps
        x = x[:step + f].copy()
        x[:f] *= up
        x[-f:] *= up[::-1]
        y = np.zeros(self.n)
        for k in range(laps):
            self.add(y, x, k * step)
        y /= loud(y)
        if beat:
            y *= 1 - beat[1] * (0.5 + 0.5 * np.cos(np.arange(self.n) / self.n * 2 * np.pi * beat[0]))
        self.out += gain * y
        return self

    def hits(self, names, gain, at, pitch=(1.0, 1.0), low=None, high=None, long=None):
        """Strikes at these times (s; a number: that many a round, by chance), each another recording and a little other pitch."""
        times = np.sort(self.rnd.uniform(0, self.n / RATE, at)) if isinstance(at, int) else at
        for k, t in enumerate(times):
            x = band(self.read(names[k % len(names)], 0, long, self.rnd.uniform(*pitch)), low, high)
            f = min(len(x) // 4, int(0.05 * RATE))
            x[-f:] *= np.linspace(1, 0, f)
            self.add(self.out, x / np.abs(x).max() * gain * self.rnd.uniform(0.7, 1.0), int(t * RATE))
        return self

    def add(self, y, x, at):
        for k in range(0, len(x), self.n):
            part = x[k:k + self.n]
            i = (at + np.arange(len(part))) % self.n
            y[i] += part


def band(x, low, high):
    if low:
        x = sosfilt(butter(2, low, 'high', fs=RATE, output='sos'), x)
    if high:
        x = sosfilt(butter(2, high, 'low', fs=RATE, output='sos'), x)
    return x


def loud(x):
    return float(np.sqrt(np.mean(x * x))) + 1e-12


LIGHT = [f'impactMetal_light_00{k}' for k in range(5)]
LEVERS = ['lever-1', 'lever-2']


def beats(secs, n, late=0.0):
    return [secs * k / n + late for k in range(n)]


# each voice: seconds a round, and what is on it (gains against a bed's 1; a strike's is its highest point's)
VOICES = {
    # a big engine on oil: the recorded generator, low, with a stroke in it
    'engine.diesel': (5, lambda v: v.bed('generator-1', 1.0, 0.3, 4.5, 0.75, low=45).bed('helicopter-2', 0.9, 0.2, 2.0, 0.8, low=40, high=900)),
    # steam or gas through blades: rushing air under a high, steady note
    'turbine.spin': (6, lambda v: v.bed('airplane-2', 0.7, 1, 11, 1.5, low=250).bed('generator-2', 0.8, 1, 12, 2.0, low=500).bed('fridge-3', 0.5, 1, 12, 1.5, low=60)),
    'motor.run': (5, lambda v: v.bed('generator-2', 1.0, 1, 12, 1.0, low=80, high=5000).bed('fridge-2', 0.5, 6, 8, 2.0)),
    # a tool on steel: four cuts a round over the running motor
    'lathe.cut': (6, lambda v: v.bed('generator-2', 0.7, 1, 12, 1.25, low=120, high=3500).hits(['drill-3', 'drill-1', 'drill-2', 'drill-3'], 3.5, beats(6, 4, 0.3), (0.62, 0.72), low=250, high=6000).hits(LEVERS, 2.5, beats(6, 4))),
    # a bit in rock: slow turning, deep, with stone cracking off
    'drill.bore': (5, lambda v: v.bed('drill-2', 0.9, 0.12, 0.9, 0.4, low=50, high=3000, beat=(10, 0.4)).bed('engineCircular_000', 0.8, 0.2, 4.5, 0.8, high=500).hits(LIGHT, 2.5, 9, (0.35, 0.5), high=2500)),
    # a digger as big as a house: rumble, chain, stone tumbling
    'quarry.dig': (6, lambda v: v.bed('engineCircular_000', 1.0, 0.2, 4.6, 0.6, low=35).bed('helicopter-2', 0.7, 0.2, 2.0, 0.5, high=700).bed('drill-2', 0.35, 0.12, 0.9, 0.3, high=2500).hits(['chain-2'], 3.0, beats(6, 8), (0.5, 0.6), high=5000).hits(['clang-3'], 4.0, [1.1, 4.3], (0.4, 0.5), high=1800)),
    # the ram comes down, the oil sighs out
    'press.stamp': (4, lambda v: v.bed('fridge-1', 0.3, 1, 12, 1.2).hits(['hiss-1', 'hiss-3'], 2.2, [0.75, 2.75], (0.6, 0.7), high=6000).hits(['clang-1', 'clang-3'], 7.0, [0.6, 2.6], (0.42, 0.46), high=2600)),
    # iron balls falling over in a drum
    'mill.tumble': (5, lambda v: v.bed('helicopter-2', 1.0, 0.2, 2.0, 0.6, high=600).bed('airplane-1', 0.35, 1, 11, 1.0, low=300, high=2500, beat=(5, 0.6)).hits(LIGHT, 3.0, 70, (0.55, 0.9), high=5000)),
    # a stirred vat, bubbling from deep down
    'vat.bubble': (6, lambda v: v.bed('fridge-1', 0.6, 1, 12, 1.0).bed('bubbles-1', 0.9, 0.0, 4.3, 0.55, low=90, high=2500).hits(['bubbles-4'], 3.0, [0.4, 3.2], (0.4, 0.5), high=3500)),
    # an arc over molten metal
    'arc.crackle': (4, lambda v: v.bed('electric-1', 1.0, 0.1, 2.9, 0.9, low=90).bed('generator-2', 0.5, 1, 12, 0.5, high=600)),
    # a drum spun so fast that it sings
    'spin.whine': (6, lambda v: v.bed('generator-2', 1.0, 1, 12, 2.4, low=300, high=7000, beat=(2, 0.2)).bed('fridge-3', 0.6, 1, 12, 1.2)),
    'cold.compressor': (6, lambda v: v.bed('fridge-2', 1.0, 6, 8, 1.0, low=50).bed('fridge-3', 0.5, 1, 12, 1.0, low=70).hits(['hiss-3'], 1.2, [2.2], (0.8, 0.8), high=7000)),
    # racks of thinking boxes: small fans, relays that tick
    'compute.work': (6, lambda v: v.bed('fridge-1', 0.8, 1, 12, 1.8, low=150).hits(LEVERS, 1.6, 26, (1.6, 2.2), low=900).bed('computerNoise_000', 0.10, 0.1, 4.7, 0.5, low=200, high=1500)),
    'fan.blow': (5, lambda v: v.bed('airplane-2', 1.0, 1, 11, 1.2, low=90, high=2600, beat=(20, 0.25)).bed('fridge-3', 0.5, 1, 12, 1.3)),
    # a split atom's heat: a deep note that goes through the floor
    'reactor.hum': (5, lambda v: v.bed('spaceEngineLow_003', 1.0, 0.2, 4.6, 1.0, low=40).bed('fridge-2', 0.5, 6, 8, 0.75).bed('airplane-1', 0.2, 1, 11, 1.0, low=500, high=3000)),
    # a sun in a bottle: deeper still, with a shimmer that comes and goes
    'fusion.hum': (6, lambda v: v.bed('spaceEngineLow_001', 1.0, 0.2, 4.6, 0.75, low=35).bed('forceField_000', 0.35, 0.05, 0.85, 0.5, low=150, high=3000, beat=(2, 0.7)).bed('generator-2', 0.25, 1, 12, 3.0, low=1200, beat=(3, 0.5))),
    # arms that reach, set down and ratchet
    'robot.work': (6, lambda v: v.bed('generator-2', 0.45, 1, 12, 1.5, low=200, high=3000).hits(['drill-2'], 2.4, [0.5, 1.9, 3.4, 4.7], (1.5, 2.0), low=500, high=6000, long=0.7).hits(LEVERS, 4.0, [1.05, 1.2, 2.5, 3.95, 5.3, 5.45], (0.7, 0.9)).hits(LIGHT, 3.5, [1.1, 4.0], (0.8, 1.0)).hits(['wrench-1'], 2.0, [2.6], (1.2, 1.2), long=1.1)),
    # four small rotors: the blades' buzz, the wash under them, the motors' note over it, never quite in step
    'robot.fly': (6, lambda v: v.bed('helicopter-2', 1.0, 0.2, 2.0, 3.4, low=130, high=3500).bed('helicopter-3', 0.5, 1, 12, 3.0, low=130, high=3000, beat=(4, 0.5)).bed('airplane-2', 0.35, 1, 11, 1.6, low=500, high=5000).bed('generator-2', 0.35, 1, 12, 2.2, low=350, high=5000, beat=(3, 0.4))),
    # jets of cold gas that hold a drone up: a steady breath, a valve and a puff now here, now there
    'drone.fly': (6, lambda v: v.bed('airplane-2', 0.8, 1, 11, 1.5, low=350, high=5000, beat=(7, 0.35)).bed('fridge-3', 0.35, 1, 12, 2.0, low=100).hits(['hiss-1', 'hiss-3'], 1.6, [0.3, 1.1, 1.6, 2.9, 3.5, 4.6, 5.4], (0.9, 1.3), low=400, high=7000, long=0.35).hits(LEVERS, 0.9, [0.27, 1.57, 2.87, 4.57], (1.6, 2.0), low=900)),
    # long blades through the air: a broad, low rush (the game swells it as each goes past the tower) over the gears' faint hum
    'windmill.turn': (6, lambda v: v.bed('airplane-2', 1.0, 1, 11, 0.7, low=70, high=1400).bed('airplane-1', 0.4, 1, 11, 0.9, low=300, high=3000).bed('fridge-3', 0.2, 1, 12, 0.8, low=50, high=500)),
    # four broad wooden blades beating the air
    'propeller.turn': (6, lambda v: v.bed('helicopter-1', 1.0, 1, 12, 1.0, low=45, high=3500).bed('helicopter-2', 0.6, 0.2, 2.0, 1.2, low=60, high=1800).bed('airplane-2', 0.3, 1, 11, 1.0, low=300, high=2500, beat=(42, 0.5))),
}


def main():
    src, out = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else 'data/sounds'
    for k, (name, (secs, make)) in enumerate(VOICES.items()):
        if len(sys.argv) > 3 and name not in sys.argv[3:]:
            continue
        v = Voice(src, secs, k)
        x = make(v).out
        # (the highest points bent and not cut, so a strike does not make its bed soft)
        x = np.tanh(x / loud(x) * 0.22) / 0.98
        with wave.open(f'{out}/{name}.wav', 'wb') as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
            w.writeframes((x.clip(-1, 1) * 32767).round().astype('<i2').tobytes())
        print(name, f'{secs} s, {20 * np.log10(loud(x)):.1f} dB, highest {np.abs(x).max():.2f}')


if __name__ == '__main__':
    main()
