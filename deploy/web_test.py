"""python -I deploy/web_test.py: web.py around a stand-in server; the page, the log and the download answer."""
import os, subprocess, sys, tempfile, time, urllib.error, urllib.request

here = os.path.dirname(os.path.abspath(__file__))
tmp = tempfile.mkdtemp()
with open(os.path.join(tmp, "TechnoApe.zip"), "wb") as f:
    f.write(b"PK-stand-in")
with open(os.path.join(tmp, "version.txt"), "w") as f:
    f.write("abc1234 <test>")
fake = "import time\nprint('[server] hello', flush=True)\nprint('[technoape-server] slow tick 3: 21.5 ms (weather 17.5, waves 1.4)\\n[technoape-server] slow tick 5: 83.0 ms (waves 73.5)', flush=True)\nprint('{\"tick\":3,\"players\":2}', flush=True)\ntime.sleep(0.5)\nprint('{\"tick\":7,\"players\":2}', flush=True)\ntime.sleep(30)"
env = dict(os.environ, WEB_PORT="17780", CLIENT_ZIP=os.path.join(tmp, "TechnoApe.zip"))
p = subprocess.Popen([sys.executable, os.path.join(here, "web.py"), sys.executable, "-c", fake], env=env, stdout=subprocess.DEVNULL)
try:
    get = lambda path: urllib.request.urlopen("http://127.0.0.1:17780" + path, timeout=5).read()
    for _ in range(50):
        time.sleep(0.1)
        try:
            log = get("/log").decode()
            if "hello" in log and '"tick":7' in log:
                break
        except OSError:
            pass
    status, rest = log.split("\n", 1)
    assert status == '{"tick":7,"players":2}', status  # the stats line is the status, not a log line
    assert "[server] hello\n" in rest and '{"tick"' not in rest, rest
    page = get("/").decode()
    assert "abc1234 &lt;test&gt;" in page and "/TechnoApe.zip" in page, page
    import json
    s = json.loads(get("/status.json"))
    assert s["stats"] == {"tick": 7, "players": 2} and s["age"] < 10 and s["version"] == "abc1234 <test>", s
    assert s["log"][0].endswith("[server] hello"), s["log"]
    perf = s["perf"]
    assert (perf["slow"], perf["late"], perf["worst_ms"], perf["worst_part"]) == (2, 1, 83.0, "waves"), perf
    if sys.platform == "linux":
        assert perf["cpu"] is not None and perf["mem_mb"] > 0, perf
    sys.path.insert(0, here)
    import web
    now = time.time()
    web.SAMPLES.extend([(now - 60, 1000, 5.0, None), (now - 30, 1570, 8.0, 2.0), (now, 2140, 11.0, 3.0)])
    assert (web.perf()["tps"], web.perf()["cpu"], web.perf()["avg_ms"]) == (19.0, 10.0, 2.5), web.perf()
    web.heard('{"tick":2160,"players":0,"air":{"t":1,"job_ms":9.000},"tick_ms":4.000}\n')
    assert web.SAMPLES[-1][3] == 4.0, web.SAMPLES[-1]
    assert get("/TechnoApe.zip") == b"PK-stand-in"
    assert get("/version.txt") == b"abc1234 <test>"
    try:
        get("/../web.py")
        raise AssertionError("served a path outside the three")
    except urllib.error.HTTPError as e:
        assert e.code == 404
    print("ok")
finally:
    p.kill()
