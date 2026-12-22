#!/usr/bin/env python3
"""The container's command (ADR 0130): runs the server given as arguments, passes its output on, and serves
a page on WEB_PORT (7780) with that output and the newest client build, CLIENT_ZIP with version.txt beside it.
The server's 5 s stats line is kept apart as the page's status, so the log holds what happened: `/log` is that
line then the log (the game's title reads its first line, crates/client menu.rs), `/status.json` the page's."""
import collections, html, json, os, re, shutil, signal, subprocess, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG = collections.deque(maxlen=5000)
STATUS = [""]
STATUS_AT = [0.0]  # when the stats line last came: none for 15 s is a server that stalled or is still baking
STARTED = time.time()
PID = [0]  # the server's process
SAMPLES = collections.deque(maxlen=13)  # (when, tick, CPU seconds used, tick_ms) at each stats line: the last minute
SLOW = collections.deque(maxlen=72000)  # (when, ms, its longest part) of each `slow tick` line: an hour of 20 a second
ZIP = os.environ.get("CLIENT_ZIP", "/data/client/TechnoApe.zip")
# a friends' build compares version.txt with its own at its start and takes the zip when they differ (ADR 0297)
FILES = {"/TechnoApe.zip": ZIP, "/version.txt": os.path.join(os.path.dirname(ZIP), "version.txt")}
PAGE = """<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1">
<title>TechnoApe &middot; Tower</title>
<link rel=icon href="data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'><circle cx='8' cy='8' r='6' fill='%%2370d4ff'/></svg>">
<style>
:root{--bg:#05080f;--panel:rgba(14,22,36,.72);--line:rgba(112,212,255,.16);--cyan:#70d4ff;--text:#e6eef7;--dim:#8a9bb0;
  --green:#6bdb73;--orange:#ff9e38;--red:#ff6b61;--mono:ui-monospace,"Cascadia Mono",Consolas,monospace}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;color:var(--text);font:15px/1.5 system-ui,"Segoe UI",sans-serif;background:var(--bg);overflow-x:hidden}
body:before{content:"";position:fixed;inset:0;z-index:-2;background:
  radial-gradient(1px 1px at 12%% 18%%,#fff8,transparent),radial-gradient(1px 1px at 73%% 9%%,#fff9,transparent),
  radial-gradient(1px 1px at 41%% 63%%,#fff6,transparent),radial-gradient(1.5px 1.5px at 88%% 44%%,#fffa,transparent),
  radial-gradient(1px 1px at 25%% 82%%,#fff7,transparent),radial-gradient(1px 1px at 60%% 35%%,#fff5,transparent),
  radial-gradient(1px 1px at 94%% 78%%,#fff8,transparent),radial-gradient(1.5px 1.5px at 6%% 52%%,#fff9,transparent),
  radial-gradient(ellipse 80%% 50%% at 70%% -10%%,#12305a 0,transparent 70%%),var(--bg)}
body:after{content:"";position:fixed;z-index:-1;width:900px;height:900px;right:-380px;bottom:-520px;border-radius:50%%;
  background:radial-gradient(circle at 35%% 30%%,#2a6fa8 0,#123d6b 38%%,#071a33 62%%,transparent 72%%);
  box-shadow:0 0 160px 40px #1d5d9a33;opacity:.55}
main{max-width:1080px;margin:0 auto;padding:40px 24px 64px}
header{display:flex;flex-wrap:wrap;align-items:flex-end;justify-content:space-between;gap:16px;margin-bottom:28px}
h1{margin:0;font:800 clamp(34px,6vw,56px)/1 var(--mono);letter-spacing:.08em;
  background:linear-gradient(180deg,#fff 0,#bdeaff 45%%,var(--cyan) 100%%);-webkit-background-clip:text;background-clip:text;color:transparent;
  filter:drop-shadow(0 0 18px #70d4ff55)}
.sub{color:var(--dim);font:13px var(--mono);letter-spacing:.18em;text-transform:uppercase;margin-top:6px}
.badge{display:inline-flex;align-items:center;gap:10px;padding:10px 18px;border-radius:999px;border:1px solid var(--line);
  background:var(--panel);backdrop-filter:blur(8px);font:600 14px var(--mono);letter-spacing:.06em;text-transform:uppercase}
.dot{width:10px;height:10px;border-radius:50%%;background:var(--dim)}
.on .dot{background:var(--green);box-shadow:0 0 0 0 #6bdb73aa;animation:pulse 2s infinite}.on{color:var(--green)}
.wait .dot{background:var(--orange)}.wait{color:var(--orange)}.off .dot{background:var(--red)}.off{color:var(--red)}
@keyframes pulse{70%%{box-shadow:0 0 0 10px #6bdb7300}100%%{box-shadow:0 0 0 0 #6bdb7300}}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(140px,1fr));gap:14px;margin-bottom:22px}
.card{background:var(--panel);border:1px solid var(--line);border-radius:14px;padding:16px 18px;backdrop-filter:blur(8px);position:relative;overflow:hidden}
.card:before{content:"";position:absolute;left:0;top:14px;bottom:14px;width:3px;border-radius:2px;background:var(--cyan);opacity:.7}
.k{color:var(--dim);font:12px var(--mono);letter-spacing:.14em;text-transform:uppercase}
.v{font:700 28px var(--mono);margin-top:4px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.two{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1.6fr);gap:22px}
@media(max-width:820px){.two{grid-template-columns:1fr}}
.panel{background:var(--panel);border:1px solid var(--line);border-radius:16px;padding:22px;backdrop-filter:blur(8px)}
h2{margin:0 0 14px;font:700 13px var(--mono);letter-spacing:.18em;text-transform:uppercase;color:var(--cyan)}
.btn{display:flex;align-items:center;justify-content:center;gap:10px;width:100%%;padding:14px;border-radius:12px;text-decoration:none;
  font:700 16px system-ui;color:#04121f;background:linear-gradient(180deg,#9be3ff,var(--cyan));box-shadow:0 8px 30px #70d4ff40,inset 0 1px #fff8;
  transition:transform .15s,box-shadow .15s}
.btn:hover{transform:translateY(-1px);box-shadow:0 12px 38px #70d4ff66,inset 0 1px #fff8}
.meta{color:var(--dim);font:12px var(--mono);text-align:center;margin:8px 0 18px}
ol{margin:0;padding:0;list-style:none;counter-reset:s}
ol li{counter-increment:s;position:relative;padding:0 0 12px 38px;color:#c8d4e2}
ol li:before{content:counter(s,decimal-leading-zero);position:absolute;left:0;top:1px;font:600 12px var(--mono);color:var(--cyan);
  border:1px solid var(--line);border-radius:6px;padding:1px 5px}
b{color:var(--text)}
.addr{display:flex;gap:8px;align-items:center;margin-top:6px}
code{font:13px var(--mono);background:#0009;border:1px solid var(--line);border-radius:6px;padding:4px 8px;color:var(--cyan)}
button{font:12px var(--mono);color:var(--dim);background:none;border:1px solid var(--line);border-radius:6px;padding:4px 8px;cursor:pointer}
button:hover{color:var(--text);border-color:var(--cyan)}
.logbar{display:flex;justify-content:space-between;align-items:center;margin-bottom:10px}.logbar h2{margin:0}
pre{margin:0;height:min(62vh,560px);overflow:auto;background:#02050acc;border:1px solid var(--line);border-radius:10px;padding:12px 14px;
  font:12.5px/1.55 var(--mono);white-space:pre-wrap;word-break:break-word;color:#b5c3d3}
pre .t{color:#4d5d70}pre .bake{color:var(--cyan)}pre .srv{color:#c9b6ff}pre .bad{color:var(--red)}pre .warn{color:var(--orange)}
footer{margin-top:26px;color:#4d5d70;font:12px var(--mono);text-align:center}
</style>
<main>
<header>
  <div><h1>TECHNOAPE</h1><div class=sub>Tower &middot; dedicated server</div></div>
  <div id=badge class="badge wait" role=status><span class=dot></span><span id=state>connecting</span></div>
</header>
<section class=grid aria-label="Server stats">
  <div class=card><div class=k>Players</div><div class=v id=players>&ndash;</div></div>
  <div class=card><div class=k>Uptime</div><div class=v id=uptime>&ndash;</div></div>
  <div class=card><div class=k>World time</div><div class=v id=world>&ndash;</div></div>
  <div class=card><div class=k>Edits</div><div class=v id=edits>&ndash;</div></div>
  <div class=card><div class=k>Build</div><div class=v id=build>%(version)s</div></div>
</section>
<h2>Performance</h2>
<section class=grid aria-label="Server performance">
  <div class=card title="Ticks a second over the last minute; 20 is full speed"><div class=k>Tick rate</div><div class=v id=tps>&ndash;</div></div>
  <div class=card title="A tick's average time over the last minute; over 50 ms the server falls behind"><div class=k>Avg tick</div><div class=v id=avg>&ndash;</div></div>
  <div class=card title="Over the last minute; 100%% is one processor core"><div class=k>CPU</div><div class=v id=cpu>&ndash;</div></div>
  <div class=card><div class=k>Memory</div><div class=v id=mem>&ndash;</div></div>
  <div class=card title="Ticks over 20 ms in the last hour"><div class=k>20+ ms / h</div><div class=v id=slow>&ndash;</div></div>
  <div class=card title="Ticks over 50 ms in the last hour: these make the server fall behind"><div class=k>50+ ms / h</div><div class=v id=late>&ndash;</div></div>
  <div class=card title="The longest tick in the last hour"><div class=k>Worst / h</div><div class=v id=worst>&ndash;</div></div>
</section>
<div class=two>
  <section class=panel>
    <h2>Join the Tower</h2>
    %(download)s
    <ol>
      <li>Start <b>Tailscale</b> and sign in to the tailnet.</li>
      <li>Open <b>TechnoApe</b> and click <b>Multiplayer</b> on the title.</li>
    </ol>
    <div class=k style="margin-top:6px">Server address</div>
    <div class=addr><code id=addr></code><button id=copy type=button>copy</button></div>
  </section>
  <section class=panel>
    <div class=logbar><h2>Server log</h2><button id=follow type=button aria-pressed=true>following</button></div>
    <pre id=log aria-label="Server log" aria-live=off></pre>
  </section>
</div>
<footer>Pillars of Simulation Engine</footer>
</main>
<script>
const $ = id => document.getElementById(id), port = '%(port)s'
$('addr').textContent = location.hostname + ':' + port
$('copy').onclick = () => navigator.clipboard.writeText($('addr').textContent).then(() => { $('copy').textContent = 'copied'; setTimeout(() => $('copy').textContent = 'copy', 1500) })
let follow = true
$('follow').onclick = () => { follow = !follow; $('follow').textContent = follow ? 'following' : 'paused'; $('follow').setAttribute('aria-pressed', follow) }
const span = s => s < 60 ? Math.floor(s) + 's' : s < 3600 ? Math.floor(s / 60) + 'm' : s < 86400 ? Math.floor(s / 3600) + 'h ' + Math.floor(s %% 3600 / 60) + 'm' : Math.floor(s / 86400) + 'd ' + Math.floor(s %% 86400 / 3600) + 'h'
const esc = s => s.replace(/[&<>]/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;'})[c])
function line(l) {
  const m = l.match(/^(\\S+ \\S+) (.*)$/), t = m ? m[1] : '', rest = esc(m ? m[2] : l)
  const k = /panic|error|failed|fatal/i.test(rest) ? 'bad' : /warn|not recording|refused/i.test(rest) ? 'warn' : rest.startsWith('[bake]') ? 'bake' : rest.startsWith('[technoape-server]') ? 'srv' : ''
  return '<span class=t>' + t.slice(11) + '</span> ' + (k ? '<span class=' + k + '>' + rest + '</span>' : rest)
}
function badge(cls, text) { $('badge').className = 'badge ' + cls; $('state').textContent = text }
async function tick() {
  try {
    const s = await (await fetch('/status.json', {cache: 'no-store'})).json(), st = s.stats, p = s.perf
    const show = (id, v, text) => $(id).textContent = v == null ? '\u2013' : text
    show('tps', p.tps, p.tps + ' / s'); show('avg', p.avg_ms, p.avg_ms + ' ms'); show('cpu', p.cpu, p.cpu + '%%'); show('mem', p.mem_mb, p.mem_mb + ' MB')
    $('slow').textContent = p.slow; $('late').textContent = p.late
    show('worst', p.worst_ms, Math.round(p.worst_ms) + ' ms'); $('worst').title = p.worst_part ? 'longest part: ' + p.worst_part : ''
    $('uptime').textContent = span(s.uptime)
    if (st && s.age < 15) {
      badge('on', 'online')
      $('players').textContent = st.players
      $('world').textContent = span(st.tick / 20); $('world').title = st.tick.toLocaleString() + ' ticks'
      $('edits').textContent = st.edits.toLocaleString()
    } else badge('wait', st ? 'not answering' : 'starting up')
    const log = $('log'), lines = s.log.map(line).join('\\n')
    if (log.dataset.n != s.log.length + s.log.at(-1)) { log.innerHTML = lines; log.dataset.n = s.log.length + s.log.at(-1); if (follow) log.scrollTop = log.scrollHeight }
  } catch (e) { badge('off', 'unreachable') }
}
tick(); setInterval(tick, 2000)
</script>
</html>"""


def version():
    try:
        return open(FILES["/version.txt"]).read().strip()
    except OSError:
        return ""


def download():
    if not os.path.isfile(ZIP):
        return '<p class=meta>No client build uploaded yet.</p>'
    v = version() or time.strftime("%Y-%m-%d %H:%M", time.localtime(os.path.getmtime(ZIP)))
    return ('<a class=btn href="/TechnoApe.zip" download>&#11015; Download TechnoApe</a><div class=meta>%s &middot; %.1f MB</div>'
            % (html.escape(v), os.path.getsize(ZIP) / 1e6))


def used():
    """The server's CPU seconds so far and its memory in MB, from Linux's /proc; None each elsewhere."""
    try:
        stat = open("/proc/%d/stat" % PID[0]).read().rsplit(")", 1)[1].split()
        pages = int(open("/proc/%d/statm" % PID[0]).read().split()[1])
        return (int(stat[11]) + int(stat[12])) / os.sysconf("SC_CLK_TCK"), round(pages * os.sysconf("SC_PAGE_SIZE") / 1e6)
    except (OSError, IndexError):
        return None, None


def perf():
    """How fast the server runs: ticks a second and CPU over the last minute, slow ticks over the last hour."""
    s, slow = list(SAMPLES), [x for x in list(SLOW) if x[0] > time.time() - 3600]
    out = {"tps": None, "avg_ms": None, "cpu": None, "mem_mb": used()[1], "slow": len(slow), "late": sum(x[1] > 50 for x in slow), "worst_ms": None, "worst_part": None}
    if len(s) > 1 and time.time() - s[-1][0] < 15:
        (t0, tick0, cpu0, _), (t1, tick1, cpu1, _) = s[0], s[-1]
        span = max(t1 - t0, 0.001)  # (lines that waited in the pipe come in the same instant)
        out["tps"] = round((tick1 - tick0) / span, 1)
        if cpu0 is not None and cpu1 is not None:
            out["cpu"] = round(100 * (cpu1 - cpu0) / span, 1)
        ms = [x[3] for x in s if x[3] is not None]  # (a server from before 2026-12-22 does not say)
        if ms:
            out["avg_ms"] = round(sum(ms) / len(ms), 1)
    if slow:
        _, out["worst_ms"], out["worst_part"] = max(slow, key=lambda x: x[1])
    return out


def heard(line):
    """One line of the server's output: a stats line is the status and a sample, any other goes to the log."""
    now = time.time()
    if line.startswith('{"tick"'):
        STATUS[0], STATUS_AT[0] = line, now
        m = re.match(r'\{"tick":(\d+)', line)
        if m:
            ms = re.search(r'"tick_ms":([\d.]+)', line)
            SAMPLES.append((now, int(m[1]), used()[0], ms and float(ms[1])))
        return
    LOG.append(time.strftime("%Y-%m-%d %H:%M:%S ") + line)
    m = re.search(r"slow tick \d+: ([\d.]+) ms \((\w+)", line)
    if m:
        SLOW.append((now, float(m[1]), m[2]))


def status():
    """The page's state: the stats line read (None before the first), its age, the container's uptime, the log."""
    try:
        stats = json.loads(STATUS[0]) if STATUS[0] else None
    except ValueError:
        stats = None
    return {"stats": stats, "age": time.time() - STATUS_AT[0], "uptime": time.time() - STARTED, "version": version(), "perf": perf(),
            "log": [l.rstrip("\n") for l in list(LOG)[-400:]]}


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/":
            short = html.escape(version().split(" ")[0]) or "&ndash;"
            page = PAGE % {"version": short, "download": download(), "port": os.environ.get("PORT", "7777")}
            self.reply("text/html; charset=utf-8", page.encode())
        elif self.path == "/log":
            self.reply("text/plain; charset=utf-8", (STATUS[0].strip() + "\n" + "".join(LOG)).encode())
        elif self.path == "/status.json":
            self.reply("application/json", json.dumps(status()).encode())
        elif self.path in FILES and os.path.isfile(FILES[self.path]):
            with open(FILES[self.path], "rb") as f:
                self.send_response(200)
                self.send_header("Content-Type", "application/octet-stream")
                self.send_header("Cache-Control", "no-store")
                self.send_header("Content-Length", str(os.fstat(f.fileno()).st_size))
                self.end_headers()
                shutil.copyfileobj(f, self.wfile)
        else:
            self.send_error(404)

    def reply(self, kind, body):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):  # the page polls every 2 s: its requests are not the server's log
        pass


def main():
    child = subprocess.Popen(sys.argv[1:], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    PID[0] = child.pid

    def stop(*_):  # docker stop: the server saves and ends on its `stop` line
        try:
            child.stdin.write("stop\n")
            child.stdin.flush()
        except OSError:
            child.terminate()

    signal.signal(signal.SIGTERM, stop)
    web = ThreadingHTTPServer(("0.0.0.0", int(os.environ.get("WEB_PORT", "7780"))), Handler)
    threading.Thread(target=web.serve_forever, daemon=True).start()
    for line in child.stdout:
        sys.stdout.write(line)
        sys.stdout.flush()
        heard(line)
    sys.exit(child.wait())  # the server ended: so does the container, and Docker starts it again


if __name__ == "__main__":
    main()
