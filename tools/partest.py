"""The workspace's tests, the test binaries side by side (tools/check.sh): `cargo test --workspace` runs them one after
another.

  python -I tools/partest.py [log] [--fast]
      builds the test binaries, runs them side by side, each in its package's folder as cargo does; all output to the
      log (default out/check/test.log), each test with its seconds, each run's own seconds and the 15 slowest tests at
      its end; exit 1 if a build or a run fails. Doc-tests are not run (there are none). --fast leaves out the tests
      tools/fast-skip.txt names (the quick gate's tier; the full gate runs them all).
  python -I tools/partest.py --check
      the runner's own test: the engine's three runs hold every engine test once.

libtest starts its tests by name, so the engine's slowest (world::volcano) started last and ended alone on an idle PC:
the engine runs as three processes, its slow modules (SLOW) from the first second. The planets the tests share
(`bake::shared`) are kept in target/test-maps/<hash of the bake's source and the data>/<hash of a small planet baked by
this very build> (`bake::kept_for_tests`), for every process and the next run: other bake code never reads them.
"""
import hashlib, json, os, pathlib, re, shutil, subprocess, sys, threading, time

# the engine's modules that hold its slowest tests, each a run of its own: (names, as libtest matches them: a
# substring; the names to leave to another run; threads)
# Threads are (tests at once, rayon's workers): a pool of 12 in each of a dozen processes had every small parallel
# step wait for a worker with no core to run on (an eruption test 162 s alone, 478 s in that crowd).
SLOW = [(["world::volcano"], [], (3, 4)), (["bake::", "hydro::"], ["world::volcano"], (5, 5))]
REST = (6, 4)
# threads a run: the whole is a little over the PC's 12, as the bots mostly wait on their server's clock
THREADS = {"bot": (12, 2), "client": (2, 1), "studio": (2, 1), "server": (3, 2)}
for k, v in enumerate(filter(None, os.environ.get("PARTEST_TRY", "").split())):  # TRY
    a, b = map(int, v.split(","))  # TRY
    if k < 2: SLOW[k] = (*SLOW[k][:2], (a, b))  # TRY
    elif k == 2: REST = (a, b)  # TRY
    else: THREADS[("studio", "server")[k - 3]] = (a, b)  # TRY

args = [a for a in sys.argv[1:] if not a.startswith("--")]
fast = "--fast" in sys.argv[1:]
log = pathlib.Path(args[0] if args else "out/check/test.log")
build = subprocess.run(["cargo", "test", "--workspace", "--no-run", "--message-format=json", *os.environ.get("CARGO_JOBS", "").split()], capture_output=True, text=True, encoding="utf-8", errors="replace")
bins = []
for line in build.stdout.splitlines():
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") == "compiler-artifact" and m.get("profile", {}).get("test") and m.get("executable"):
        bins.append((m["executable"], pathlib.Path(m["manifest_path"]).parent, m["target"]["kind"]))
if build.returncode != 0 or not bins:
    log.write_text(build.stderr, encoding="utf-8")
    sys.exit(1)
skip = []
if fast:
    names = pathlib.Path(__file__).with_name("fast-skip.txt").read_text(encoding="utf-8").splitlines()
    for n in names:
        if n.strip() and not n.startswith("#"):
            skip += ["--skip", n.strip()]
runs = []  # (exe, folder, threads, arguments)
for exe, cwd, kind in bins:
    if cwd.name == "engine" and "lib" in kind:
        leave = lambda names: [a for m in names for a in ("--skip", m)]
        runs += [(exe, cwd, n, names + leave(not_these)) for names, not_these, n in SLOW]
        runs.append((exe, cwd, REST, leave([m for names, _, _ in SLOW for m in names])))
    else:
        runs.append((exe, cwd, THREADS.get(cwd.name, (2, 1)), []))
if "--check" in sys.argv:
    names = lambda exe, cwd, more: re.findall(r"^(\S+): test$", subprocess.run([exe, "--list", *more], cwd=cwd, capture_output=True, text=True).stdout, re.M)
    halves = [(e, c, m) for e, c, _, m in runs if m]
    every, split = names(*halves[0][:2], []), [n for h in halves for n in names(*h)]
    assert len(halves) == len(SLOW) + 1 and every and sorted(split) == sorted(every), (len(every), len(split))
    print(f"{len(every)} engine tests, each in one of the engine's runs")
    sys.exit(0)
# the shared planets' folder: the hash of the bake's source and all the data (the rest: the probe in kept_for_tests)
h = hashlib.sha256()
for f in sorted([*pathlib.Path("crates/engine/src/bake").rglob("*.rs"), *pathlib.Path("data").glob("*.toml"), pathlib.Path("Cargo.lock"), pathlib.Path("Cargo.toml")]):
    h.update(f.as_posix().encode() + b"\0" + f.read_bytes() + b"\0")
maps = pathlib.Path("target/test-maps").resolve()
for old in maps.glob("*"):
    if old.name != h.hexdigest()[:16]:
        shutil.rmtree(old, ignore_errors=True)
maps = maps / h.hexdigest()[:16]
maps.mkdir(parents=True, exist_ok=True)
# each test's seconds (libtest's --report-time, unstable: RUSTC_BOOTSTRAP lets the stable runner take it)
env = dict(os.environ, RUSTC_BOOTSTRAP="1", TECHNOAPE_TEST_MAPS=str(maps))
timed = ["-Z", "unstable-options", "--report-time"]
done, t0 = [None] * len(runs), time.time()
def one(k):
    exe, cwd, threads, more = runs[k]
    p = subprocess.run([exe, *timed, f"--test-threads={threads[0]}", *more, *skip], cwd=cwd, env=dict(env, RAYON_NUM_THREADS=str(threads[1])), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    done[k] = (p.returncode, p.stdout, time.time() - t0)
each = [threading.Thread(target=one, args=(k,)) for k in range(len(runs))]
[t.start() for t in each]
[t.join() for t in each]
ok = all(r == 0 for r, _, _ in done)
out = [build.stderr] + [f"     Running {run[0]}\n{text}" for run, (_, text, _) in zip(runs, done)]
times = sorted(((float(s), name) for name, s in re.findall(r"^test (\S+) \.\.\. \w+ <([\d.]+)s>", "\n".join(out), re.M)), reverse=True)
out.append("slowest tests:\n" + "\n".join(f"  {s:8.1f} s  {name}" for s, name in times[:15]))
out.append("runs, seconds to their end:\n" + "\n".join(f"  {s:8.1f} s  {pathlib.Path(r[0]).stem} {' '.join(r[3])}" for r, (_, _, s) in zip(runs, done)))
log.write_text("\n".join(out), encoding="utf-8")
sys.exit(0 if ok else 1)
