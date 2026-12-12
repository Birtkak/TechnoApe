"""Cuts the downloaded recordings into data/sounds/ (2026-12-10, Pixabay; see data/sounds/credits.toml).

    python -I tools/cut-sounds.py <folder of the sources as 48 kHz mono WAV> [data/sounds]

The sources are the Pixabay mp3s decoded by ffmpeg (`-ac 1 -ar 48000 -c:a pcm_f32le`), each named as it was
downloaded. Loops are cut where their loudness matches and crossfaded (equal power), so the end runs into the
start; one-shots run from their onset to their tail with a short fade. Written as the game's other recordings:
48 kHz, mono, 16 bit. `tools/sound-seams.py` checks the loops' seams.
"""
import json
import os
import sys

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfilt, sosfiltfilt

RATE = 48000
SRC, OUT = sys.argv[1], (sys.argv[2] if len(sys.argv) > 2 else "data/sounds")


def load(stem):
    rate, x = wavfile.read(os.path.join(SRC, stem + ".wav"))
    assert rate == RATE and x.ndim == 1, f"{stem}: decode it 48 kHz mono first"
    # (no DC or rumble under the floor of hearing)
    return sosfiltfilt(butter(2, 25, "highpass", fs=RATE, output="sos"), x.astype(np.float64))


def s(t):
    return int(round(t * RATE))


def rms(x):
    return float(np.sqrt(np.mean(x * x)))


def fade(y, fin, fout):
    y = y.copy()
    a, b = s(fin), s(fout)
    if a:
        y[:a] *= np.sin(np.linspace(0, np.pi / 2, a)) ** 2
    if b:
        y[-b:] *= np.cos(np.linspace(0, np.pi / 2, b)) ** 2
    return y


def onset(x, floor_db=-40.0):
    """The first sample over `floor_db` under the peak, less 5 ms."""
    over = np.nonzero(np.abs(x) > np.abs(x).max() * 10 ** (floor_db / 20))[0]
    return max(0, over[0] - s(0.005))


def tail(x, floor_db=-50.0):
    """The last sample whose 20 ms loudness is over `floor_db` under the loudest."""
    w = s(0.02)
    env = np.array([rms(x[i:i + w]) for i in range(0, len(x) - w, w)])
    keep = np.nonzero(env > env.max() * 10 ** (floor_db / 20))[0]
    return min(len(x), (keep[-1] + 1) * w)


def onsets(x, gap, n, rise_db=9.0, floor_db=-30.0):
    """Up to `n` onsets at least `gap` s apart: a 5 ms loudness that rises `rise_db` over the 40 ms before it
    and stands within `floor_db` of the loudest; the strongest kept, in time order."""
    w = s(0.005)
    env = np.array([rms(x[i:i + w]) for i in range(0, len(x) - w, w)]) + 1e-9
    db = 20 * np.log10(env)
    top = db.max()
    hits = []
    for i in range(8, len(db)):
        if db[i] > top + floor_db and db[i] - db[i - 8:i].min() > rise_db:
            if not hits or (i - hits[-1][0]) * w >= s(gap):
                hits.append((i, db[i:i + 20].max()))
            elif db[i:i + 20].max() > hits[-1][1] and (i - hits[-1][0]) * w < s(0.03):
                hits[-1] = (hits[-1][0], db[i:i + 20].max())
    hits = sorted(sorted(hits, key=lambda h: -h[1])[:n])
    return [max(0, i * w - s(0.008)) for i, _ in hits]


def loop(x, a, b, xf, search=1.0):
    """A loop from about `a` to about `b` s: `b` moved within `search` s to where the loudness over the
    crossfade matches the start's, the first `xf` s faded from the end's continuation into the start."""
    a, f = s(a), s(xf)
    want = rms(x[a:a + f])
    best = min(range(max(a + f, s(b - search)), min(len(x) - f, s(b + search)), s(0.01)), key=lambda e: abs(np.log(rms(x[e:e + f]) / want)))
    y = x[a:best].copy()
    t = np.linspace(0, np.pi / 2, f)
    y[:f] = x[a:a + f] * np.sin(t) + x[best:best + f] * np.cos(t)
    return y


def lowpass_loop(y, hz):
    """A loop low-passed round its seam: filtered three times over, the middle kept."""
    sos = butter(2, hz, "lowpass", fs=RATE, output="sos")
    return sosfiltfilt(sos, np.tile(y, 3))[len(y):2 * len(y)]


written = []


def write(name, y, row, kind, src, peak=None, level=None, gain=1.0):
    """`peak`: the loudest sample (one-shots); `level`: the loop's mean loudness as heard, after the row's
    `gain` (the bank multiplies a recording by it)."""
    if level is not None:
        y = y * (level / gain / rms(y))
    if peak is not None:
        y = y * (peak / np.abs(y).max())
    # (a loop whose level would clip is made as loud as it can be, a little quieter than asked)
    y = y * min(1.0, 0.98 / np.abs(y).max())
    p = np.abs(y).max()
    wavfile.write(os.path.join(OUT, name), RATE, np.round(y * 32767).astype(np.int16))
    written.append({"file": name, "row": row, "kind": kind, "source": src, "seconds": round(len(y) / RATE, 3), "peak_db": round(20 * np.log10(p), 1), "rms_db": round(20 * np.log10(rms(y)), 1), "heard_rms": round(rms(y) * gain, 4)})


def loudest(y, w=0.1):
    """The mean loudness of its loudest `w` s: how loud a short sound is heard."""
    n = s(w)
    return max(rms(y[i:i + n]) for i in range(0, max(1, len(y) - n + 1), s(0.005)))


def takes(row, x, starts, length, fout, src, peak=0.708, stops=None):
    """Takes from each of `starts`, `length` s long at most and never into the next of `stops` (all onsets),
    all as loud as each other by their loudest 100 ms (the middle one's peak at `peak`), none past 0.95."""
    cut = []
    for st in starts:
        ends = [st + s(length)] + [o - s(0.01) for o in (stops or starts) if o > st]
        y = x[st:min(ends + [len(x)])]
        y = y[:tail(y)]
        cut.append(fade(y, 0.002, min(fout, len(y) / RATE / 2)))
    want = float(np.median([loudest(y) * peak / np.abs(y).max() for y in cut]))
    for j, y in enumerate(cut):
        y = y * (want / loudest(y))
        write(f"{row}.wav" if j == 0 else f"{row}.{j}.wav", y * min(1.0, 0.95 / np.abs(y).max()), row, "one-shot", src)


def limit(y, db, release=0.08):
    """Peaks over `db` under the loudest held down to it (an instant attack, `release` s back): a sparse
    crackle made fuller so its loop can be heard as loud as a steady one."""
    thr = np.abs(y).max() * 10 ** (-db / 20)
    g = np.minimum(1.0, thr / np.maximum(np.abs(y), 1e-9))
    # the gain falls at once and rises again slowly; run twice round the loop, so its seam is as anywhere else
    a, prev, out = np.exp(-1.0 / (release * RATE)), 1.0, np.empty_like(g)
    for _ in range(2):
        for i, v in enumerate(g):
            prev = v if v < prev else a * prev + (1 - a) * v
            out[i] = prev
    g = out
    return y * g


def one(row, stem, fout, floor_db=-50.0, peak=0.708, start=None, end=None):
    x = load(stem)
    x = x[s(start):] if start is not None else x[onset(x):]
    if end is not None:
        x = x[:s(end)]
    x = x[:tail(x, floor_db)]
    write(f"{row}.wav", fade(x, 0.002, fout), row, "one-shot", stem, peak=peak)


# --- the weather: kept low (the developer, 2026-12-09: "still off", "too loud mostly"); a breeze barely there ---
# (row gains of data/sounds.toml: breeze 2.0, wind 2.0, rain 0.8, rain.in 0.7)
write("breeze.wav", loop(load("storegraphic-soft-wind-318856"), 7.5, 21.0, 1.5), "breeze", "loop", "storegraphic-soft-wind-318856", level=0.12, gain=2.0)
write("wind.wav", loop(load("dragon-studio-winter-wind-402331"), 1.5, 17.5, 1.5), "wind", "loop", "dragon-studio-winter-wind-402331", level=0.18, gain=2.0)
write("wind.dry.wav", loop(load("tanweraman-desert-wind-1-350398"), 1.0, 27.0, 1.5), "wind.dry", "loop", "tanweraman-desert-wind-1-350398", level=0.15, gain=2.0)
write("rustle.wav", loop(load("dragon-studio-wind-rustling-grass-339094"), 1.0, 25.0, 1.5), "rustle", "loop", "dragon-studio-wind-rustling-grass-339094", level=0.05, gain=1.0)
rain = loop(load("boons_freak-rain-sound-188158"), 10.0, 34.0, 1.0)
write("rain.wav", rain, "rain", "loop", "boons_freak-rain-sound-188158", level=0.06, gain=0.8)
write("rain.in.wav", lowpass_loop(rain, 950.0), "rain.in", "loop", "boons_freak-rain-sound-188158", level=0.045, gain=0.7)
one("thunder", "hiqeui-single-lightning-bolt_1-640538", 1.5, floor_db=-45.0, peak=0.891)

# --- caves ---
write("cave.wav", loop(load("mavopix-deep-cave-159876"), 3.0, 21.0, 1.5), "cave", "loop", "mavopix-deep-cave-159876", level=0.04, gain=1.0)
drips = load("zenosounds-cave-water-dripping-625149")
takes("cave.drip", drips, onsets(drips, 2.0, 4, floor_db=-20.0), 3.0, 1.0, "zenosounds-cave-water-dripping-625149")

# --- fire and steam ---
# the open fire (a campfire, a fire in the world) roars; the fireplace crackles, its sparse snaps held 10 dB down
write("fire.wav", loop(load("maxhammarback-fire-sound-efftect-21991"), 1.0, 13.0, 1.0), "fire", "loop", "maxhammarback-fire-sound-efftect-21991", level=0.07, gain=0.8)
write("hearth.wav", limit(loop(load("soundreality-fire-crackling-sound-499636"), 20.0, 36.0, 1.0), 10.0), "hearth", "loop", "soundreality-fire-crackling-sound-499636", level=0.035, gain=0.8)
one("flint.strike", "freesound_community-flint-strike-38491", 0.15)
one("torch.light", "floraphonic-fire-torch-whoosh-2-186586", 0.12)
rattle = load("freesound_community-oil-lantern-rattle-65109")
takes("lantern.rattle", rattle, onsets(rattle, 1.0, 6, floor_db=-18.0), 1.0, 0.25, "freesound_community-oil-lantern-rattle-65109")
write("boiler.run.wav", loop(load("spinopel-gas-boiler-456323"), 4.0, 20.0, 1.0), "boiler.run", "loop", "spinopel-gas-boiler-456323", level=0.05, gain=0.5)
write("steam.valve.wav", loop(load("dragon-studio-steam-hissing-2-386162"), 0.2, 0.9, 0.2, search=0.1), "steam.valve", "loop", "dragon-studio-steam-hissing-2-386162", level=0.025, gain=0.22)
write("gear.creak.wav", limit(loop(load("freesound_community-rusty-gears-62898"), 10.0, 26.0, 1.0), 6.0), "gear.creak", "loop", "freesound_community-rusty-gears-62898", level=0.02, gain=0.35)

# --- the body: eating, the jetpack's pushes (ten a second over each other: short grains of the loop) ---
one("eat", "nahtt-eat-323883", 0.15)
jet = load("freesound_community-good-jetpack-sound-loop-96693")
for k, st in enumerate([0.02, 0.12, 0.22, 0.32, 0.42, 0.52]):
    write("jet.wav" if k == 0 else f"jet.{k}.wav", fade(jet[s(st):s(st + 0.3)], 0.08, 0.15), "jet", "one-shot", "freesound_community-good-jetpack-sound-loop-96693", peak=0.708)

# --- footsteps: single steps cut at their onsets ---
for row, stem, gap, n in [
    ("step.stone", "freeeverythingxx-walking-on-concrete-ver-2-268513", 0.3, 8),
    ("step.wood", "soumages-walking-on-wood-363349", 0.3, 8),
    ("step.gravel", "kokoreli777-walking-on-a-gravel-169409", 0.35, 8),
]:
    x = load(stem)
    takes(row, x, onsets(x, gap, n), 0.35, 0.1, stem)
leaves = load("musicholder-walking-on-leaves-260279")
steps = onsets(leaves, 0.4, 16, floor_db=-36.0)
# the leaves: the plants' step and the grass's, eight steps each, every other one (both spread over the walk)
takes("step.plant", leaves, steps[0::2], 0.4, 0.12, "musicholder-walking-on-leaves-260279", stops=steps)
takes("step.grass", leaves, steps[1::2], 0.4, 0.12, "musicholder-walking-on-leaves-260279", stops=steps)  # (then tools/grass-steps.py, once, ADR 0454)

# ===== the second set (2026-12-10) =====


def beats(x, a, n, xf=0.06):
    """A loop of `n` beats from the onset of the one about `a` s in: cut just before onsets, so the seam's
    crossfade lies in the quiet before a beat."""
    on = [o for o in onsets(x, 0.3, 400, floor_db=-20.0) if o >= s(a)]
    st, en = on[0] - s(xf + 0.02), on[n] - s(xf + 0.02)
    return loop(x, st / RATE, en / RATE, xf, search=0.01)


def grains(row, stem, starts, length, fout, peak=0.708):
    x = load(stem)
    takes(row, x, [s(t) for t in starts], length, fout, stem, peak=peak)


def calls(row, parts, gap, floor_db=-24.0, length=3.0):
    """Takes of `row` from several sources: (stem, how many) each, cut at their onsets."""
    j = 0
    for stem, n in parts:
        x = load(stem)
        st = onsets(x, gap, n, floor_db=floor_db)
        before = len(written)
        takes(row, x, st, length, 0.3, stem)
        for w in written[before:]:
            new = f"{row}.wav" if j == 0 else f"{row}.{j}.wav"
            os.replace(os.path.join(OUT, w["file"]), os.path.join(OUT, "_" + new))
            w["file"] = new
            j += 1
    for w in written:
        if os.path.exists(os.path.join(OUT, "_" + w["file"])):
            os.replace(os.path.join(OUT, "_" + w["file"]), os.path.join(OUT, w["file"]))


# --- the wind chime (the developer's own pick, in place of the OpenGameArt strikes) ---
x = load("freesound_community-wind-chime-small-64660")
takes("chime.ring", x, onsets(x, 2.0, 5, floor_db=-12.0), 2.4, 0.6, "freesound_community-wind-chime-small-64660")

# --- water and lava: ambience loops near them, and under water (kept quiet) ---
write("lava.wav", loop(load("freesound_community-lava-loop-3-28887"), 2.0, 26.0, 1.0), "lava", "loop", "freesound_community-lava-loop-3-28887", level=0.05, gain=1.0)
write("water.flow.wav", loop(load("loswin23-flowing-river-water-459071"), 10.0, 34.0, 1.5), "water.flow", "loop", "loswin23-flowing-river-water-459071", level=0.04, gain=1.0)
write("water.calm.wav", loop(load("alex_jauk-water-flow-ambience-196397"), 0.5, 7.6, 1.0, search=0.4), "water.calm", "loop", "alex_jauk-water-flow-ambience-196397", level=0.03, gain=1.0)
write("underwater.wav", loop(load("freesound_community-underwater-ambience-6201"), 4.0, 28.0, 1.5), "underwater", "loop", "freesound_community-underwater-ambience-6201", level=0.05, gain=1.0)
for row, stem, gap, n, length in [
    ("step.water", "freesound_community-wading-in-a-shallow-river-32234", 0.45, 8, 0.5),
    ("step.snow", "dragon-studio-footsteps-in-the-snow-499652", 0.35, 8, 0.4),
    ("step.metal", "freesound_community-metal-footsteps-14727", 0.35, 8, 0.4),
]:
    x = load(stem)
    takes(row, x, onsets(x, gap, n), length, 0.12, stem)

# --- animals: single calls ---
calls("boar.grunt", [("freesound_community-pig-grunt-100272", 1), ("freesound_community-pig-squeak-47166", 1)], 0.5, length=1.0)
calls("wolf.growl", [("alice_soundz-scary-wolf-growling-224086", 4)], 4.0, floor_db=-12.0, length=4.0)
one("wolf.howl", "freeeverythingxx-wolf-howl-268619", 1.0)
calls("deer.call", [("freesound_community-deer-meewing-01-31634", 3), ("dragon-studio-deer-snort-472365", 1), ("dragon-studio-deer-grunt-472371", 1)], 1.2, floor_db=-18.0, length=1.8)
calls("hare.squeak", [("freesound_community-rabbit-oinks-and-squeaks-71608", 5)], 1.0, floor_db=-18.0, length=1.0)
write("crickets.wav", loop(load("freesound_community-crickets-17862"), 30.0, 54.0, 1.5), "crickets", "loop", "freesound_community-crickets-17862", level=0.025, gain=0.25)

# --- the player ---
write("heartbeat.wav", beats(load("soundreality-heartbeat-549797"), 0.5, 4), "heartbeat", "loop", "soundreality-heartbeat-549797", level=0.07, gain=0.9)
x = load("freesound_community-panting-7108")
takes("pant", x, onsets(x, 0.5, 4, floor_db=-20.0), 0.7, 0.25, "freesound_community-panting-7108")
one("hurt", "driken5482-retro-hurt-2-236675", 0.05)

# --- machines and the clock ---
x = load("freesound_community-clock-tick-76039")
takes("clock.tick", x, onsets(x, 0.5, 2, floor_db=-12.0), 0.15, 0.04, "freesound_community-clock-tick-76039")
# (a cart clacks at each joint it rolls over, up to eight a second: short grains of its rolling)
grains("cart.clack", "freesound_community-orecart_move_1-100470", [0.3, 1.5, 2.9], 0.35, 0.15, peak=0.3)
write("dynamo.hum.wav", loop(load("creatorarts-water-engine-dynamo-noisy-sound-323367"), 2.0, 14.0, 1.0), "dynamo.hum", "loop", "creatorarts-water-engine-dynamo-noisy-sound-323367", level=0.05, gain=0.25)
# (the drill plays a take a hit: half-second grains of its running)
grains("drill", "freesound_community-drill-86224", [0.3, 1.6, 3.0, 4.4], 0.5, 0.15)
write("crusher.grind.wav", loop(load("jackhammer-or-crusher-sound-562174"), 0.5, 6.5, 0.5, search=0.4), "crusher.grind", "loop", "jackhammer-or-crusher-sound-562174", level=0.08, gain=0.45)
write("saw.whine.wav", loop(load("freesound_community-saw-running-82131"), 0.4, 5.6, 0.5, search=0.3), "saw.whine", "loop", "freesound_community-saw-running-82131", level=0.035, gain=0.35)
calls("hammer.strike", [("freesound_community-metal-hammer-clink-94604", 4), ("freesound_community-hammer-6145", 4)], 0.5, floor_db=-12.0, length=0.9)

# --- doors and gates ---
one("open.gate", "dobcommunications-creaky-wooden-gate-opens-170210", 0.15)
one("close.gate", "dobcommunications-wood-gate-closes-170209", 0.15)
one("open.door", "dragon-studio-opening-door-sfx-454240", 0.1)
one("close.door", "spyderst-door-shut-586825", 0.15, peak=0.5)


print(json.dumps(written))
