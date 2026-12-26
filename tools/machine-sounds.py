"""Makes the voices of the machines, loops of recordings, and the sounds of a few things hands do (`TAKES`) and of the animals (`CALLS`): `python3 tools/machine-sounds.py <recordings> [out folder] [row]`.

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


# each voice: seconds a round, and what is on it (gains against a bed's 1; a strike's is its highest point's); how loud, where it is mostly
# strikes with silence between (0.22: they would be bent flat)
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
    # a boat under way: water parting at the bow and running along the hull, a small motor under it
    'boat.run': (6, lambda v: v.bed('pour-2', 1.0, 0.45, 1.6, 0.55, low=90, high=2600, beat=(3, 0.35)).bed('airplane-1', 0.45, 1, 11, 0.8, low=120, high=1200, beat=(2, 0.3)).bed('generator-2', 0.3, 1, 12, 0.9, low=80, high=900).hits(['splash-4', 'splash-2', 'splash-5'], 1.3, [0.4, 2.3, 3.5, 5.1], (0.55, 0.7), low=120, high=2500)),
    # iron wheels rolling on iron rails: a low rumble with a grind in it, and now and then a rattle of the tub
    'cart.roll': (5, lambda v: v.bed('engineCircular_002', 0.8, 0.2, 4.6, 0.6, low=50, high=900).bed('airplane-1', 0.7, 1, 11, 0.7, low=70, high=1600, beat=(5, 0.3)).hits(LIGHT, 1.0, 9, (0.4, 0.55), high=2500)),
    # a lift: the winch's motor and its rope over the wheel
    'lift.run': (5, lambda v: v.bed('generator-2', 1.0, 1, 12, 0.8, low=80, high=2500).bed('fridge-2', 0.6, 6, 8, 1.2).hits(['chain-2'], 0.7, beats(5, 5), (0.8, 0.9), low=300, high=4000)),
    # small things that stand in a room, heard from a few steps off (each a new row at the end: a voice's chances go by its place here)
    # a fan on a desk: thin blades, a small motor, a tick at the end of the grille
    'fan.desk': (5, lambda v: v.bed('airplane-2', 1.0, 1, 11, 1.9, low=250, high=4200, beat=(15, 0.2)).bed('generator-2', 0.25, 1, 12, 1.6, low=200, high=1800)),
    # a rack of computers: many small fans, a disk that seeks
    'rack.hum': (6, lambda v: v.bed('fridge-1', 1.0, 1, 12, 2.0, low=140, high=5000).bed('airplane-2', 0.3, 1, 11, 2.2, low=600, high=5000).hits(LEVERS, 0.8, 11, (2.2, 2.8), low=1500)),
    # brass wheels that turn each other over slowly: a tooth at a time, the axle now and then
    'gears.turn': (6, lambda v: v.hits(LEVERS, 1.0, beats(6, 12), (1.3, 1.6), low=500, high=6000).hits(['chain-2'], 0.5, [0.9, 3.9], (0.9, 1.0), low=300, high=3000, long=0.6).bed('airplane-1', 0.03, 1, 11, 0.8, low=150, high=900), 0.06),
    # a steam engine small enough for a table: two soft puffs a turn over its ticking rod
    'engine.toy': (4, lambda v: v.hits(['hiss-1', 'hiss-3'], 1.0, beats(4, 4), (0.9, 1.05), low=300, high=5000, long=0.3).hits(LEVERS, 0.5, beats(4, 4, 0.5), (1.5, 1.7), low=700).bed('fridge-1', 0.06, 1, 12, 1.2, low=80, high=900), 0.06),
    # a valve that sighs: a thread of steam, and a puff when it has had enough
    'pipe.hiss': (6, lambda v: v.bed('hiss-1', 0.12, 0.1, 0.6, 1.3, low=1200, high=8000).hits(['hiss-3', 'hiss-1'], 1.0, [0.8, 4.1], (0.8, 1.0), low=250, high=6000), 0.06),
    # sparks off a coil: short snaps, some in a run, over a thin hum
    'coil.zap': (5, lambda v: v.hits(['electric-1'], 1.0, [0.2, 0.42, 1.5, 2.3, 2.45, 2.62, 3.9, 4.5], (0.9, 1.5), low=250, high=8000, long=0.16).bed('electric-1', 0.07, 0.1, 2.9, 0.7, low=90, high=1500), 0.06),
    # a rocket's fire: a jet's roar brought low, its rush, and the tearing over it
    'ship.engine': (6, lambda v: v.bed('airplane-2', 1.0, 1, 11, 0.7, low=30).bed('airplane-1', 0.8, 1, 11, 1.3, low=350).bed('thrusterFire_002', 0.6, 0.2, 4.6, 0.7, low=60, high=5000).bed('airplane-2', 0.45, 1, 11, 2.0, low=800, high=6000), 0.36),
    # air torn apart by a ship that comes in: deeper than its engines, and it flutters
    'ship.entry': (7, lambda v: v.bed('airplane-1', 1.0, 1, 11, 0.5, low=30, beat=(46, 0.35)).bed('airplane-2', 0.9, 1, 11, 0.9, low=200, high=2500, beat=(17, 0.4)).bed('airplane-1', 0.6, 1, 11, 1.6, low=600, high=4500), 0.36),
    # a gas flame as tall as an ape
    'airship.burner': (5, lambda v: v.bed('thrusterFire_002', 0.7, 0.2, 4.6, 1.2, low=130, high=4000).bed('airplane-2', 0.9, 1, 11, 2.0, low=200).bed('airplane-1', 0.45, 1, 11, 2.0, low=900, high=6000).bed('campfire-1', 0.3, 1, 13, 1.3, low=250, high=5000)),
    # electric motors' whine, and tyres on grit
    'rover.drive': (4, lambda v: v.bed('generator-2', 0.7, 1, 12, 1.4, low=120, high=3000).bed('engineCircular_000', 0.4, 0.2, 4.5, 0.6, high=1500).bed('airplane-1', 0.7, 1, 11, 1.6, low=250, high=2500, beat=(9, 0.3))),
    # driven wheels gripping a tower: a strong motor, a whine that rides over it, and the joints of the tower going by
    'climber.run': (5, lambda v: v.bed('generator-2', 0.9, 1, 12, 1.3, low=90, high=3500).bed('engineCircular_002', 0.7, 0.2, 4.6, 1.1, low=70, high=2500).bed('airplane-1', 0.35, 1, 11, 1.4, low=400, high=4500).hits(LIGHT, 0.8, beats(10, 5), (0.5, 0.56), low=120, high=2500)),
}


# what hands do, once: `row: [take, ...]`, a take being pieces laid over each other,
# (recording, from s, long s, pitch, gain, at s, low, high)
TAKES = {
    # the rim goes under, water runs in, the last of it drips off
    'bucket.scoop': [[(s, 0.0, 0.5, p, 1.0, 0.0, 60, 6000), ('pour-2', f, 0.55, 1.1, 0.7, 0.12, 120, 7000)] for s, p, f in (('splash-5', 0.8, 0.45), ('splash-2', 0.75, 0.95), ('splash-4', 0.8, 2.0))],
    # a bucketful tips out and lands
    'bucket.pour': [[('pour-2', 0.3, 1.0, 0.85, 0.8, 0.0, 80, 7000), ('splash-3', f, 0.9, 0.85, 0.8, 0.18, 60, 5000)] for f in (0.45, 1.05)],
    # a lever as long as a hand goes over and catches
    'lever.throw': [[(a, 0.0, 0.2, 0.7, 1.0, 0.0, 60, 6000), ('metalLatch', 0.0, 0.25, p, 0.45, 0.05, 200, 7000)] for a, p in (('lever-1', 0.6), ('lever-2', 0.7))],
    # a spanner takes hold of a nut and turns it
    'wrench.turn': [[('wrench-2', f, 0.38, 0.85, 1.0, 0.0, 200, 8000), ('impactMetal_light_002', 0.0, 0.25, 0.9, 0.3, 0.02, 200, 6000)] for f in (0.0, 0.42, 0.98)],
    # a thing let go of: a sleeve and a little air
    'drop.toss': [[(c, 0.0, 0.32, p, 1.0, 0.0, 90, 4000)] for c, p in (('cloth1', 1.3), ('cloth3', 1.2), ('cloth1', 1.5))],
    # a blow on fur and flesh, and one on a shell
    'hit.body': [[(g, f, 0.22, p, 1.0, 0.0, 50, 1600), ('cloth1', 0.1, 0.2, 1.2, 0.35, 0.0, 200, 3500)] for g, f, p in (('ground_slam-1', 0.2, 1.5), ('ground_slam-4', 0.0, 1.7), ('ground_slam-1', 0.18, 1.8))],
    'hit.shell': [[('lever-1', 0.0, 0.18, p, 1.0, 0.0, 250, 5000), ('ground_slam-3', 0.05, 0.15, 1.9, 0.5, 0.0, 120, 1500)] for p in (0.62, 0.7, 0.56)],
    # what is worn, put on or off: cloth and hide drawn over; plates and a buckle; a suit's thick cloth, its lock and a breath of its air
    'wear.cloth': [[(a, 0.0, 0.5, p, 1.0, 0.0, 90, 5000), (b, 0.0, 0.4, p * 1.1, 0.7, 0.24, 90, 5000)] for a, b, p in (('cloth1', 'cloth3', 0.85), ('cloth3', 'cloth1', 0.8), ('cloth1', 'cloth3', 0.95))],
    'wear.metal': [[('cloth1', 0.0, 0.5, 0.85, 0.5, 0.0, 90, 4000), ('chain-2', f, 0.3, 0.75, 0.6, 0.05, 250, 6000), (m, 0.0, 0.35, p, 0.8, 0.16, 180, 5000), ('metalLatch', 0.0, 0.2, 0.8, 0.5, 0.4, 250, 6000)]
                   for f, m, p in ((0.0, 'impactMetal_light_000', 0.6), (0.1, 'impactMetal_light_003', 0.62), (0.05, 'impactMetal_light_002', 0.65))],
    'wear.suit': [[('cloth1', 0.0, 0.5, 0.6, 1.0, 0.0, 70, 3500), ('cloth3', 0.0, 0.45, 0.65, 0.8, 0.35, 70, 3500), ('metalLatch', 0.0, 0.25, p, 0.7, 0.72, 200, 6000), (h, 0.05, 0.7, 0.8, 0.35, 0.8, 300, 5000)] for p, h in ((0.65, 'hiss-1'), (0.7, 'hiss-2'))],
    # film on ribs, a stroke of arms long
    'wings.flap': [[('cloth3', 0.0, 0.45, p, 1.0, 0.0, 70, 3000), ('whoosh-1', 0.0, 0.7, p * 0.9, 0.6, 0.03, 80, 2500)] for p in (0.62, 0.68, 0.56)],
    # a thump, then fire that swells
    'ship.ignite': [[('lowFrequency_explosion_000', 0.05, 1.9, 0.7, 1.0, 0.0, 25, 2000), ('whoosh-3', f, 0.8, p, 0.6, 0.1, 60, 4000), ('thunder-1', 0.45, 2.6, 0.8, 0.7, 0.15, 30, 3000)] for f, p in ((0.0, 0.42), (1.2, 0.38))],
    # the blow, then plates that tear and settle
    'ship.crash': [[(c, 0.0, 1.5, p, 1.0, 0.0, 30, 6000), ('ground_slam-2', 0.0, 0.4, 0.45, 0.8, 0.0, 30, 4000), ('explosionCrunch_002', 0.0, 1.2, p, 0.6, 0.06, 40, 4000), ('tire_skid-1', 0.0, 0.6, 0.3, 0.3, 0.3, 120, 3000), (g, f, 1.2, 0.5, 0.35, 0.7, 80, 3000)]
                   for c, p, g, f in (('car_crash-1', 0.6, 'gate-2', 0.0), ('car_crash-2', 0.55, 'gate-2', 1.0), ('car_crash-1', 0.5, 'gate-3', 0.4))],
    # a drum of iron splits, and all its steam is out at once
    'boiler.burst': [[('explosionCrunch_002', 0.0, 1.2, p, 1.0, 0.0, 40, 5000), ('lowFrequency_explosion_000', 0.05, 1.8, 0.9, 0.9, 0.0, 30, 2000), (h, 0.0, 0.85, 0.4, 0.45, 0.05, 300, 6000), (c, 0.45, 1.0, 0.7, 0.5, 0.5, 150, 5000)]
                     for p, h, c in ((0.8, 'hiss-1', 'car_crash-1'), (0.7, 'hiss-2', 'car_crash-2'))],
    # a hut of steel set down on four feet: the ground takes it, its plates ring, its braces settle and it breathes out
    'pod.land': [[('ground_slam-2', 0.0, 0.5, 0.5, 1.0, 0.0, 30, 3000), (a, 0.0, 0.7, p, 0.6, 0.02, 60, 4000), ('lowFrequency_explosion_001', 0.05, 0.8, 0.8, 0.5, 0.0, 25, 700), ('creak2', 0.02, 0.4, 0.4, 0.25, 0.35, 150, 3000), (h, 0.05, 0.8, 0.7, 0.3, 0.45, 300, 5000)]
                 for a, p, h in (('impactPlate_heavy_000', 0.55, 'hiss-1'), ('impactPlate_heavy_002', 0.5, 'hiss-2'))],
    # a pack caught by magnets: their grip winding down, the clang as it seats, a latch
    'pack.catch': [[('forceField_000', 0.0, 0.7, p, 0.45, 0.0, 80, 3000), (a, 0.0, 0.6, 0.7, 1.0, 0.06, 80, 5000), ('ground_slam-3', 0.0, 0.3, 0.7, 0.6, 0.06, 40, 2500), ('metalLatch', 0.0, 0.25, 0.7, 0.4, 0.42, 200, 6000)]
                   for a, p in (('impactMetal_heavy_000', 0.8), ('impactMetal_heavy_001', 0.7))],
    # a load shot off along a rail: a blow and the air closing behind it
    'driver.shot': [[('lowFrequency_explosion_001', 0.05, 0.9, p, 1.0, 0.0, 30, 2000), ('ground_slam-2', 0.0, 0.4, 0.6, 0.7, 0.0, 60, 4000), ('whoosh-1', 0.0, 1.2, p, 0.25, 0.04, 200, 4000)] for p in (0.85, 0.75)],
    'rover.knock': [[(g, 0.0, 0.4, 0.85, 1.0, 0.0, 50, 4500), (i, 0.0, 0.4, 0.9, 0.5, 0.01, 60, 3500)] for g, i in (('ground_slam-1', 'impactPlate_heavy_000'), ('ground_slam-3', 'impactPlate_heavy_002'), ('ground_slam-4', 'impactPlate_heavy_000'))],
    # a puff of steam, the line whips out, the hook bites
    'grapple': [[('hiss-3', 0.0, 0.4, p, 0.6, 0.0, 150, 6000), ('whip-1', 0.0, 0.5, p, 1.0, 0.01, 100, 6000), (m, 0.0, 0.25, 0.8, 0.5, 0.2, 200, 7000)] for p, m in ((0.8, 'impactMetal_light_000'), (0.9, 'impactMetal_light_002'), (0.72, 'impactMetal_light_003'))],
    # a hull that gives a little: hinges and gates, ten times as slow
    'hull.groan': [[(c, f, n, p, 1.0, 0.0, 45, 1200), ('gate-2', g, 0.6, 0.2, 0.5, 0.1, 60, 900)] for c, f, n, p, g in (
        ('creak2', 0.02, 0.2, 0.09, 0.0), ('gate-3', 0.1, 0.7, 0.2, 0.3), ('creak1', 0.12, 0.14, 0.06, 0.1), ('gate-3', 1.6, 0.8, 0.25, 0.0), ('creak2', 0.52, 0.2, 0.08, 0.35), ('gate-3', 0.9, 0.6, 0.17, 0.2))],
}

# blows so loud that they bend
BLASTS = {'ship.ignite', 'ship.crash', 'boiler.burst', 'driver.shot'}

# the animals' calls, takes too, all of a row equally loud; one that has no recording of its own is a near relation, higher or lower
CALLS = {
    'goat.bleat': [[(s, 0.05, 0.9, p, 1.0, 0.0, 250, 6000)] for s, p in (('sheep-1', 1.25), ('sheep-2', 1.3), ('sheep-1', 1.45), ('sheep-2', 1.15))],
    # a cow far down in its chest
    'bison.low': [[('cow-1', 0.1, 1.2, p, 1.0, 0.0, 40, 1800)] for p in (0.55, 0.62, 0.5)],
    # small dogs' barks, two or three quickly
    'fox.bark': [[(s, 0.0, 0.3, p * q, g, at, 350, 7000) for at, q, g in calls] for s, p, calls in (
        ('dog-2', 1.35, ((0.0, 1.0, 0.9), (0.34, 1.03, 1.0))),
        ('dog-5', 1.3, ((0.0, 1.0, 1.0), (0.3, 1.04, 0.9), (0.62, 0.97, 0.7))),
        ('dog-2', 1.5, ((0.0, 1.0, 1.0), (0.4, 0.95, 0.8))))],
    # a horse's neigh broken off short, over and over
    'zebra.bray': [[('horse-1', 0.36 + f, 0.26, p * q, g, at, 300, 6000) for at, q, g in ((0.0, 1.0, 0.8), (0.27, 1.08, 1.0), (0.54, 1.12, 1.0), (0.81, 1.04, 0.7))]
                   for f, p in ((0.0, 1.35), (0.15, 1.45), (0.05, 1.25))],
    # a long complaint with a gargle under it
    'camel.groan': [[('cow-1', 0.1, 1.2, p, 1.0, 0.0, 70, 2200), ('pig-3', 0.0, 0.9, p * 0.62, 0.5, 0.15, 60, 1500)] for p in (0.78, 0.7, 0.85)],
    # a colony's donkey-like quacks, low and in a row
    'penguin.bray': [[('duck-2', f, n, p, 1.0, 0.0, 200, 5000)] for f, n, p in ((0.95, 1.05, 0.7), (0.18, 0.72, 0.65), (3.06, 0.98, 0.7), (4.24, 0.48, 0.6))],
    'frog.croak': [[(s, 0.0, n, p, 1.0, 0.0, 120, 6000)] for s, n, p in (('frog-1', 0.45, 0.9), ('frog-2', 0.75, 0.9), ('frog-3', 0.4, 0.85), ('frog-4', 0.19, 0.8))],
    'gull.cry': [[(s, f, n, 1.0, 1.0, 0.0, 600, 9000)] for s, f, n in (('seagull-2', 0.08, 1.0), ('seagull-3', 0.3, 1.1), ('seagull-4', 0.03, 0.75), ('seagull-5', 0.06, 0.75))],
    'duck.quack': [[(s, f, n, 1.0, 1.0, 0.0, 250, 8000)] for s, f, n in (('duck-2', 0.18, 0.72), ('duck-2', 0.95, 0.45), ('duck-3', 0.08, 0.42), ('duck-2', 4.24, 0.48))],
    # a crow's voice, small and shrill, twice
    'parrot.squawk': [[('crow-1', 0.0, 0.5, p, 1.0, 0.0, 500, 9000), ('crow-1', f, 0.4, p * 1.15, 0.8, at, 500, 9000)] for p, f, at in ((1.6, 0.0, 0.4), (1.75, 0.1, 0.36), (1.5, 0.05, 0.5), (1.9, 0.0, 0.33))],
    # and the same bird as large as a heron
    'heron.croak': [[('crow-1', 0.0, 0.55, p, 1.0, 0.0, 120, 3500)] for p in (0.62, 0.55, 0.68)],
    # air through a gazelle's nose, twice when it means it
    'gazelle.snort': [[('hiss-3', 0.02, 0.16, 0.55 * q, 1.0 * q, at, 250, 3500) for at, q in calls] + [('pig-3', 0.0, 0.2, 1.1, 0.4, 0.0, 200, 2500)] for calls in (((0.0, 1.0),), ((0.0, 0.95), (0.3, 1.0)), ((0.0, 1.08),))],
    # it draws its head in and its breath goes out
    'tortoise.hiss': [[(h, 0.0, 0.8, p, 1.0, 0.0, 200, 3000)] for h, p in (('hiss-2', 0.6), ('hiss-1', 0.55), ('hiss-3', 0.65))],
    # its claws and legs on stone
    'crab.click': [[('typing-1', f, n, p, 1.0, 0.0, 700, 9000)] for f, n, p in ((0.0, 0.32, 1.5), (0.95, 0.4, 1.4), (2.3, 0.35, 1.6), (3.5, 0.4, 1.5))],
    # struck, where the voice itself would not do: a wolf yelps and does not howl, a boar squeals, a robin breaks off its song
    'wolf.cry': [[('dog-2', 0.05, 0.28, p, 1.0, 0.0, 400, 6000), ('dog-2', 0.05, 0.28, p * 1.12, g, 0.2, 400, 6000)] for p, g in ((1.7, 0.6), (1.85, 0.0), (1.6, 0.8))],
    'boar.cry': [[('pig-3', f, 0.8, p, 1.0, 0.0, 200, 7000)] for f, p in ((0.0, 1.35), (0.5, 1.45), (0.1, 1.55))],
    'robin.cry': [[('crow-1', 0.02, 0.3, p, 1.0, 0.0, 1500, 12000)] for p in (3.0, 3.4, 2.8)],
}


def take(src, pieces):
    v = Voice(src, 0.01, 0)
    laid = [(int(at * RATE), gain, band(v.read(name, start, long, pitch), low, high)) for name, start, long, pitch, gain, at, low, high in pieces]
    y = np.zeros(max(at + len(x) for at, _, x in laid))
    for at, gain, x in laid:
        f = min(len(x) // 3, int(0.09 * RATE))
        x[-f:] *= np.cos(np.linspace(0, np.pi / 2, f)) ** 2
        x[:96] *= np.linspace(0, 1, 96)
        y[at:at + len(x)] += gain * x / np.abs(x).max()
    return y / np.abs(y).max() * 0.9


def loudest(x):
    """Its loudest fifth of a second."""
    w = RATE // 5
    return max(loud(x[i:i + w]) for i in range(0, max(1, len(x) - w), w // 20))


def save(path, x):
    with wave.open(path, 'wb') as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
        w.writeframes((x.clip(-1, 1) * 32767).round().astype('<i2').tobytes())


def main():
    src, out = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else 'data/sounds'
    for k, (name, (secs, make, *level)) in enumerate(VOICES.items()):
        if len(sys.argv) > 3 and name not in sys.argv[3:]:
            continue
        v = Voice(src, secs, k)
        x = make(v).out
        # (the highest points bent and not cut, so a strike does not make its bed soft)
        x = np.tanh(x / loud(x) * (level[0] if level else 0.22)) / 0.98
        save(f'{out}/{name}.wav', x)
        print(name, f'{secs} s, {20 * np.log10(loud(x)):.1f} dB, highest {np.abs(x).max():.2f}')
    for name, takes in (TAKES | CALLS).items():
        if len(sys.argv) > 3 and name not in sys.argv[3:]:
            continue
        made = [take(src, pieces) for pieces in takes]
        if name in BLASTS:
            made = [np.tanh(2.5 * x) * 0.9 for x in made]
        if name in CALLS:
            level = min(map(loudest, made))
            made = [x * level / loudest(x) for x in made]
        for k, x in enumerate(made):
            save(f'{out}/{name}.wav' if k == 0 else f'{out}/{name}.{k}.wav', x)
        print(name, f'{len(takes)} takes')


if __name__ == '__main__':
    main()
