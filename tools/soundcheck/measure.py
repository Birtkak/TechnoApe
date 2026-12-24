"""How loud every sound and every scene of soundcheck is, and what drowns out what.

    python3 measure.py <out folder of soundcheck> [rows|scenes] [name]

Loudness is in LUFS (BS.1770: how loud an ear finds it), a one-shot's by its loudest 0.4 s. `over` is how far a sound
stands over all the others in its best band of hearing, in dB, at its clear moments: under about -4 it is drowned."""
import json
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import lfilter, resample_poly, stft

RATE = 48000
SHELF = ([1.53512485958697, -2.69169618940638, 1.19839281085285], [1, -1.69065929318241, 0.73248077421585])
HIGH = ([1.0, -2.0, 1.0], [1, -1.99004745483398, 0.99007225036621])
# Bark's bands: what the ear hears apart
EDGES = np.array([20, 100, 200, 300, 400, 510, 630, 770, 920, 1080, 1270, 1480, 1720, 2000, 2320, 2700, 3150, 3700, 4400, 5300, 6400, 7700, 9500, 12000, 15500])


def read(p):
    rate, x = wavfile.read(p)
    x = x.astype(np.float64)
    if rate != RATE:
        g = np.gcd(rate, RATE)
        x = resample_poly(x, RATE // g, rate // g, axis=0)
    return x


def power(x, window=0.4, hop=0.1):
    """K-weighted power of both ears by window."""
    k = lfilter(*HIGH, lfilter(*SHELF, x, axis=0), axis=0)
    n = int(window * RATE)
    p = np.concatenate([[0], np.cumsum((k**2).sum(1))])
    if len(x) < n:
        return np.array([p[-1] / n])
    at = np.arange(0, len(x) - n + 1, int(hop * RATE))
    return (p[at + n] - p[at]) / n


def lufs(p):
    return -0.691 + 10 * np.log10(np.maximum(p, 1e-12))


def integrated(p):
    """BS.1770's gated mean."""
    a = p[lufs(p) > -70]
    if not len(a):
        return -120.0
    a = a[lufs(a) > lufs(a.mean()) - 10]
    return float(lufs(a.mean()))


def bands(x):
    f, _, z = stft(x, RATE, nperseg=4096, noverlap=2048, axis=0)
    p = (np.abs(z) ** 2).sum(1)
    return np.stack([p[(f >= a) & (f < b)].sum(0) for a, b in zip(EDGES, EDGES[1:])])


def tone(x):
    """Its middle pitch by energy, and the shares under 150 Hz and over 4 kHz."""
    s = np.abs(np.fft.rfft(x.mean(1))) ** 2
    f = np.fft.rfftfreq(len(x), 1 / RATE)
    c = np.cumsum(s) / max(s.sum(), 1e-20)
    return float(f[np.searchsorted(c, 0.5)]), float(c[np.searchsorted(f, 150)]), float(1 - c[np.searchsorted(f, 4000)])


def row(job):
    r, files = job
    out = []
    for f in files:
        x = read(f) * np.sqrt(0.5)  # (each ear's share of a sound in the middle)
        p = power(x)
        out.append((integrated(p) if r["loop"] else float(lufs(p.max())), float(np.abs(x).max() / np.sqrt(0.5)), *tone(x), len(x) / RATE))
    a = np.array(out)
    return dict(name=r["name"], loop=r["loop"] > 0, loud=a[:, 0].mean(), swing=np.ptp(a[:, 0]), peak=a[:, 1].max(), hz=np.median(a[:, 2]), low=a[:, 3].mean(), high=a[:, 4].mean(), secs=a[:, 5].mean(), takes=len(a))


def scene(p):
    x, heard = read(p / "sum.wav"), read(p.with_suffix(".wav"))
    stems = {f.stem: read(f) for f in sorted(p.glob("*.wav")) if f.stem != "sum"}
    b = {k: bands(v) for k, v in stems.items()}
    total = sum(b.values())
    rows = {}
    for k, v in stems.items():
        mine, rest = b[k], total - b[k]
        # (a loud band drowns its neighbours too, some 12 dB a band up and 25 down)
        spread = np.maximum(rest, np.maximum(np.vstack([np.zeros_like(rest[:1]), rest[:-1]]) * 0.06, np.vstack([rest[1:], np.zeros_like(rest[:1])]) * 0.003))
        on = mine.sum(0) > mine.sum(0).max() * 0.05
        over = 10 * np.log10(np.maximum(mine, 1e-14) / np.maximum(spread, 1e-9))
        over = np.where(mine > mine.sum(0) * 0.05, over, -99).max(0)[on]
        rows[k] = dict(over=float(np.percentile(over, 75)) if len(over) else -99.0, loud=float(lufs(power(v).max())))
    loud = lufs(power(heard))
    peak = np.abs(x).max(1)
    crushed = 20 * np.log10(np.maximum(peak, 1e-9) / np.maximum(np.abs(heard).max(1), 1e-9))
    return dict(name=p.name, whole=integrated(power(heard)), top=float(loud.max()), usual=float(np.median(loud)), peak=float(peak.max()), over1=float((peak > 1).mean()), crushed=float(np.percentile(crushed, 99.9)), rows=rows, line=[round(float(v), 1) for v in loud[::5]])


def main():
    out = Path(sys.argv[1])
    what, only = (sys.argv[2:] + ["scenes"])[0], (sys.argv + [None] * 4)[3]
    with ProcessPoolExecutor() as ex:
        if what == "rows":
            rows = json.loads((out / "rows.json").read_text())
            jobs = [(r, sorted((out / "rows").glob(r["name"].replace("[", "") + "@*.wav"))) for r in rows if not r["name"].startswith("base.")]
            got = [dict(g, bus=r["bus"], reach=r["reach"]) for g, (r, _) in zip(ex.map(row, jobs), jobs)]
            (out / "rows-measured.json").write_text(json.dumps(got))
            for g in sorted(got, key=lambda g: (g["loop"], -g["loud"])):
                print(f"{g['name']:18}{'loop' if g['loop'] else '    '} {g['loud']:6.1f} LUFS  takes {g['takes']} differ {g['swing']:4.1f}  peak {g['peak']:.2f}  {g['hz']:5.0f} Hz  low {g['low']:4.0%}  high {g['high']:4.0%}  {g['secs']:5.2f} s  reach {g['reach']}")
            return
        dirs = sorted(p for p in out.iterdir() if (p / "sum.wav").exists() and only in (None, p.name))
        got = list(ex.map(scene, dirs))
        (out / "scenes-measured.json").write_text(json.dumps(got))
        for s in got:
            print(f"\n{s['name']}: {s['whole']:.1f} LUFS, usual {s['usual']:.1f}, loudest {s['top']:.1f}; sum's peak {s['peak']:.2f}, over 1 for {s['over1']:.1%}, pressed down {s['crushed']:.1f} dB")
            print("  " + ", ".join(f"{k} {v['loud']:.0f} ({v['over']:+.0f})" for k, v in sorted(s["rows"].items(), key=lambda kv: -kv[1]["loud"])))


if __name__ == "__main__":
    main()
