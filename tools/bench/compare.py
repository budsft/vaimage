#!/usr/bin/env python3
"""Compare vaimage with feh and Gwenview: startup, paced navigation, RAM/VRAM.

Each app runs fullscreen with throw-away XDG config/cache/data dirs, so your
real settings, recent files and thumbnail caches are never touched.

Timing sources (all wall-clock, compared with this script's own clock):
  vaimage   `--bench` output stamps (frameSwapped), cross-checked against the
            Wayland commit of that frame
  Gwenview  WAYLAND_DEBUG=client: wl_surface.commit on the toplevel; a window
            title containing WxH marks the moment a document is loaded
  feh       LD_PRELOAD shim (xtime.c) logging XClearWindow, which is how feh
            puts a new image on screen
Navigation is user-paced, one step per `--interval` seconds: vaimage through
`--bench-interval`, Gwenview through its D-Bus action go_next, feh through
SIGUSR1 (its "next image" signal in slideshow mode).

Memory is reported as USS (private memory, what quitting the app frees), PSS
and RSS over the process tree; VRAM from nvidia-smi when available.

Usage:
  cargo run --release --manifest-path tools/gen-testdata/Cargo.toml -- /tmp/vaimage-data
  cargo build --release
  tools/bench/compare.py --data /tmp/vaimage-data all
  tools/bench/compare.py --data /tmp/vaimage-data --apps vaimage,feh nav --set small

Needs: python3-gobject (for D-Bus), a C compiler and libX11 headers (for the
feh shim), and the apps you compare. Run it in a Wayland session with the
screen unlocked; the apps will take over the screen while it runs.
"""
import argparse
import json
import os
import re
import shutil
import signal
import statistics as stats
import subprocess
import sys
import tempfile
import threading
import time

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
GAP = 0.1  # a burst of frames ends after this much idle time
TICK = os.sysconf("SC_CLK_TCK")
MB = 1 << 20
APPS = ["vaimage", "gwenview", "feh"]


def natkey(s):
    return [int(t) if t.isdigit() else t.lower() for t in re.split(r"(\d+)", s)]


# ---------------------------------------------------------------- processes
def children_map():
    m = {}
    for p in os.listdir("/proc"):
        if p.isdigit():
            try:
                st = open(f"/proc/{p}/stat").read()
                m.setdefault(int(st.rsplit(")", 1)[1].split()[1]), []).append(int(p))
            except OSError:
                pass
    return m


def tree(pid):
    m, out, todo = children_map(), [], [pid]
    while todo:
        p = todo.pop()
        out.append(p)
        todo += m.get(p, [])
    return out


def proc_mem(pid):
    """(rss, pss, uss, cpu_seconds) of one process."""
    rss = pss = uss = 0
    try:
        for l in open(f"/proc/{pid}/status"):
            if l.startswith("VmRSS:"):
                rss = int(l.split()[1]) * 1024
        for l in open(f"/proc/{pid}/smaps_rollup"):
            if l.startswith("Pss:"):
                pss = int(l.split()[1]) * 1024
            elif l.startswith(("Private_Clean:", "Private_Dirty:", "Private_Hugetlb:")):
                uss += int(l.split()[1]) * 1024
        f = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
        cpu = sum(int(x) for x in f[11:15]) / TICK
    except OSError:
        return 0, 0, 0, 0.0
    return rss, pss, uss, cpu


def tree_mem(pid):
    tot = [0, 0, 0, 0.0]
    for p in tree(pid):
        for i, v in enumerate(proc_mem(p)):
            tot[i] += v
    return tot


def gpu_mem(pids):
    """Sum of per-process GPU memory (MiB) from nvidia-smi, or None."""
    if not shutil.which("nvidia-smi"):
        return None
    try:
        out = subprocess.run(["nvidia-smi"], capture_output=True, text=True, timeout=5).stdout
    except Exception:
        return None
    tot = 0
    for l in out.splitlines():
        m = re.match(r"\|\s+\d+\s+\S+\s+\S+\s+(\d+)\s+\S+\s+.*?(\d+)MiB", l)
        if m and int(m[1]) in pids:
            tot += int(m[2])
    return tot


class Sampler(threading.Thread):
    """Samples the app's process tree every 50 ms."""

    def __init__(self, pid):
        super().__init__(daemon=True)
        self.pid, self.samples, self.stop_ev = pid, [], threading.Event()

    def run(self):
        while not self.stop_ev.is_set():
            t = time.time()
            rss, pss, uss, cpu = tree_mem(self.pid)
            if rss == 0:
                break
            self.samples.append((t, rss, pss, uss, cpu))
            time.sleep(0.05)

    def at(self, t):
        best = None
        for s in self.samples:
            if s[0] <= t:
                best = s
        return best or (self.samples[0] if self.samples else None)


# ---------------------------------------------------------------- log parsing
def parse_wayland(path, t0):
    """Toplevel surface commits and window titles from a WAYLAND_DEBUG log."""
    base = t0 - (t0 % 86400)  # WAYLAND_DEBUG prints UTC time of day
    main, commits, titles = None, [], []
    for l in open(path, errors="replace"):
        m = re.match(r"\[(\d+):(\d+):(\d+\.\d+)\]", l)
        if not m:
            continue
        ts = base + int(m[1]) * 3600 + int(m[2]) * 60 + float(m[3])
        if ts < t0 - 3600:
            ts += 86400
        if main is None:
            g = re.search(r"get_xdg_surface\(new id xdg_surface#\d+, wl_surface#(\d+)\)", l)
            if g:
                main = g[1]
        c = re.search(r"-> wl_surface#(\d+)\.commit\(\)", l)
        if c and c[1] == main:
            commits.append(ts)
        t = re.search(r'set_title\("(.*)"\)', l)
        if t:
            titles.append((ts, t[1]))
    return commits, titles


def parse_shim(path):
    if not os.path.exists(path):
        return []
    return [(float(t), w) for t, w in (l.split() for l in open(path) if l.strip())]


def burst_end(times, start):
    last = start
    for t in times:
        if t < start:
            continue
        if t - last > GAP:
            break
        last = t
    return last


def first_after(times, t):
    return next((x for x in times if x >= t), None)


def wait_until(pred, timeout):
    end = time.time() + timeout
    while time.time() < end:
        if pred():
            return True
        time.sleep(0.01)
    return False


# ---------------------------------------------------------------- harness
class Bench:
    def __init__(self, args):
        self.a = args
        self.out = args.out or tempfile.mkdtemp(prefix="vaimage-bench-")
        os.makedirs(self.out, exist_ok=True)
        iso = os.path.join(self.out, "xdg")
        for d in ("config", "cache", "data"):
            os.makedirs(os.path.join(iso, d), exist_ok=True)
        kdeglobals = os.path.expanduser("~/.config/kdeglobals")
        if os.path.exists(kdeglobals):  # same theme/platform settings as the session
            shutil.copy(kdeglobals, os.path.join(iso, "config"))
        if args.screen:
            w, h = args.screen.lower().split("x")
            os.makedirs(os.path.join(iso, "config", "vaimage"), exist_ok=True)
            with open(os.path.join(iso, "config", "vaimage", "config.toml"), "w") as f:
                f.write(f"screen_width = {int(w)}\nscreen_height = {int(h)}\n")
        self.env = dict(os.environ, XDG_CONFIG_HOME=f"{iso}/config", XDG_CACHE_HOME=f"{iso}/cache",
                        XDG_DATA_HOME=f"{iso}/data", QT_FORCE_STDERR_LOGGING="1")
        self.env.pop("QT_QPA_PLATFORM", None)
        self.shim = None
        self.warmed = False

    def warmup(self, img):
        """One discarded launch per app: the first launch with fresh cache
        dirs compiles shaders/pipelines (slower, and more memory)."""
        if self.warmed or self.a.no_warmup:
            return
        self.warmed = True
        for app in self.a.apps:
            self.run(app, [img], steps=0, settle=0.5, interval=1.0, tag="warmup")

    def files(self, set_):
        d = os.path.join(self.a.data, set_)
        return [os.path.join(d, f) for f in sorted(os.listdir(d), key=natkey)]

    def build_shim(self):
        if self.shim:
            return self.shim
        so = os.path.join(self.out, "xtime.so")
        src = os.path.join(os.path.dirname(os.path.abspath(__file__)), "xtime.c")
        cc = os.environ.get("CC", "cc")
        subprocess.run([cc, "-O2", "-shared", "-fPIC", "-o", so, src, "-ldl"], check=True)
        self.shim = so
        return so

    def gwenview_next(self, pid):
        from gi.repository import Gio, GLib
        bus = Gio.bus_get_sync(Gio.BusType.SESSION)

        def call(name, path, iface, method, args=None):
            return bus.call_sync(name, path, iface, method, args, None, 0, -1, None)

        def find():
            names = call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                         "ListNames").unpack()[0]
            for n in names:
                if not n.startswith(":"):
                    continue
                try:
                    p = call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                             "GetConnectionUnixProcessID", GLib.Variant("(s)", (n,))).unpack()[0]
                except Exception:
                    continue
                if p == pid:
                    return n

        found = []
        wait_until(lambda: found.append(find()) or found[-1] is not None, 10)
        name = found[-1]
        if not name:
            raise RuntimeError("Gwenview's D-Bus connection not found")
        return lambda: call(name, "/gwenview/MainWindow_1/actions/go_next", "org.qtproject.Qt.QAction", "trigger")

    def run(self, app, imgs, steps, settle, interval, tag):
        log = os.path.join(self.out, f"{app}-{tag}.log")
        stdout_path = os.path.join(self.out, f"{app}-{tag}.stdout")
        env = dict(self.env)
        if app == "vaimage":
            cmd = [self.a.vaimage, "-f", "--bench", str(steps), "--bench-interval", str(int(interval * 1000)), imgs[0]]
            env["WAYLAND_DEBUG"] = "client"
        elif app == "gwenview":
            cmd = ["gwenview", "-f", imgs[0]]
            env["WAYLAND_DEBUG"] = "client"
        else:
            cmd = ["feh", "-F", "--scale-down", "--xinerama-index", str(self.a.feh_xinerama), *imgs]
            env["LD_PRELOAD"] = self.build_shim()
            env["XTIME_LOG"] = log
        stdout = open(stdout_path, "w")
        stderr = open(log if app != "feh" else log + ".stderr", "w")
        t0 = time.time()
        p = subprocess.Popen(cmd, env=env, stdout=stdout, stderr=stderr)
        samp = Sampler(p.pid)
        samp.start()
        reqs, res = [], {"app": app, "tag": tag}
        try:
            if app == "vaimage":
                wait_until(lambda: "first frame" in open(stdout_path).read(), 15)
            elif app == "gwenview":
                wait_until(lambda: any(re.search(r"\d+x\d+", t) for _, t in parse_wayland(log, t0)[1]), 15)
            else:
                wait_until(lambda: any(w == "clear" for _, w in parse_shim(log)), 15)
            time.sleep(settle)
            t_open = time.time()
            gpu_open = gpu_mem(set(tree(p.pid)))
            gpu_last = None
            if app == "vaimage":  # quits by itself after the paced steps
                end = time.time() + steps * (interval + 1.5) + 10
                while p.poll() is None and time.time() < end:
                    g = gpu_mem(set(tree(p.pid)))
                    gpu_last = g if g else gpu_last
                    time.sleep(0.25)
            else:
                nxt = self.gwenview_next(p.pid) if app == "gwenview" else (lambda: p.send_signal(signal.SIGUSR1))
                for _ in range(steps):
                    reqs.append(time.time())
                    nxt()
                    time.sleep(interval)
                gpu_last = gpu_mem(set(tree(p.pid)))
            t_end = time.time()
            end_sample = samp.samples[-1] if samp.samples else None
        finally:
            samp.stop_ev.set()
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(5)
                except subprocess.TimeoutExpired:
                    p.kill()
            samp.join()
            stdout.close()
            stderr.close()

        nav_first, nav_settled = [], []
        if app == "vaimage":
            out = open(stdout_path).read()
            commits, _ = parse_wayland(log, t0)
            swap = float(re.search(r"first frame .*@([\d.]+)", out)[1])
            # The frame's commit happens inside eglSwapBuffers, just before frameSwapped.
            c = max((x for x in commits if x <= swap + 0.002), default=swap)
            res["first"] = res["settled"] = (c - t0) * 1000
            nav_first = [float(x) for x in re.findall(r"presented ([\d.]+) ms", out)]
            nav_settled = list(nav_first)
            t_open = swap + interval * 0.9  # before the first paced step
        elif app == "gwenview":
            commits, titles = parse_wayland(log, t0)
            loaded = next(t for t, s in titles if re.search(r"\d+x\d+", s))
            f = first_after(commits, loaded)
            res["first"], res["settled"] = (f - t0) * 1000, (burst_end(commits, f) - t0) * 1000
            for i, r in enumerate(reqs):
                name = os.path.basename(imgs[i + 1])
                limit = reqs[i + 1] if i + 1 < len(reqs) else t_end
                tt = next((t for t, s in titles if t >= r and s.startswith(name + " ") and re.search(r"\d+x\d+", s)), None)
                f = first_after(commits, tt) if tt and tt < limit else None
                if f is not None and f < limit:
                    nav_first.append((f - r) * 1000)
                    nav_settled.append((burst_end([c for c in commits if c < limit], f) - r) * 1000)
        else:
            clears = [t for t, w in parse_shim(log) if w == "clear"]
            f = clears[0]
            res["first"], res["settled"] = (f - t0) * 1000, (burst_end(clears, f) - t0) * 1000
            for i, r in enumerate(reqs):
                limit = reqs[i + 1] if i + 1 < len(reqs) else t_end
                f = first_after(clears, r)
                if f is not None and f < limit:
                    nav_first.append((f - r) * 1000)
                    nav_settled.append((burst_end([c for c in clears if c < limit], f) - r) * 1000)
        res["nav_first"], res["nav_settled"] = nav_first, nav_settled

        s_open, s = samp.at(t_open), samp.samples
        for i, k in ((1, "rss"), (2, "pss"), (3, "uss")):
            res[f"{k}_open"] = s_open[i] / MB
            res[f"{k}_end"] = end_sample[i] / MB if end_sample else None
            res[f"{k}_peak"] = max(x[i] for x in s) / MB
        res["cpu_s"] = end_sample[4] if end_sample else None
        res["gpu_open"], res["gpu_end"] = gpu_open, gpu_last
        return res

    def startup(self, set_):
        img = self.files(set_)[0]
        self.warmup(img)
        results = []
        for i in range(self.a.runs):
            for app in self.a.apps:  # interleaved so drift hits every app alike
                r = self.run(app, [img], steps=0, settle=1.0, interval=2.0, tag=f"start-{set_}-{i}")
                results.append(r)
                print(f"startup {set_} #{i} {app:9} first {r['first']:7.1f} ms  USS {r['uss_open']:6.0f} MB", flush=True)
                time.sleep(0.5)
        self.save(f"startup-{set_}", results)
        return results

    def nav(self, set_):
        imgs = self.files(set_)
        steps = min(self.a.steps, len(imgs) - 1)
        self.warmup(imgs[0])
        results = []
        for i in range(self.a.nav_runs):
            for app in self.a.apps:
                r = self.run(app, imgs, steps=steps, settle=1.0, interval=self.a.interval, tag=f"nav-{set_}-{i}")
                results.append(r)
                med = stats.median(r["nav_first"]) if r["nav_first"] else float("nan")
                print(f"nav {set_} #{i} {app:9} median step {med:6.1f} ms  USS end {r['uss_end']:6.0f} MB", flush=True)
                time.sleep(0.5)
        self.save(f"nav-{set_}", results)
        return results

    def save(self, name, results):
        with open(os.path.join(self.out, f"{name}.json"), "w") as f:
            json.dump(results, f, indent=1)


# ---------------------------------------------------------------- report
def q(v, p):
    v = sorted(v)
    return v[min(len(v) - 1, int(round(p * (len(v) - 1))))]


def med(v):
    v = [x for x in v if x is not None]
    return stats.median(v) if v else float("nan")


def summarize(out_dir, apps):
    for set_ in ("big", "small"):
        path = os.path.join(out_dir, f"startup-{set_}.json")
        if os.path.exists(path):
            rs = json.load(open(path))
            print(f"\nStartup, {set_} (exec -> first image frame, ms; memory after open)")
            print(f"{'app':9} {'median':>7} {'min':>6} {'p90':>6} {'settled':>8} | {'USS':>5} {'PSS':>5} {'RSS':>5} {'VRAM':>5} {'CPU s':>6}")
            for a in apps:
                r = [x for x in rs if x["app"] == a]
                if not r:
                    continue
                f = [x["first"] for x in r]
                print(f"{a:9} {med(f):7.0f} {min(f):6.0f} {q(f, .9):6.0f} {med([x['settled'] for x in r]):8.0f} | "
                      f"{med([x['uss_open'] for x in r]):5.0f} {med([x['pss_open'] for x in r]):5.0f} "
                      f"{med([x['rss_open'] for x in r]):5.0f} {med([x['gpu_open'] or 0 for x in r]):5.0f} "
                      f"{med([x['cpu_s'] for x in r]):6.2f}")
        path = os.path.join(out_dir, f"nav-{set_}.json")
        if os.path.exists(path):
            rs = json.load(open(path))
            print(f"\nNavigation, {set_} (request -> first frame of the next image, ms; memory in MB)")
            print(f"{'app':9} {'n':>3} {'median':>7} {'p95':>6} {'max':>6} {'settled':>8} | {'USS open':>8} {'USS end':>8} {'USS peak':>8} {'VRAM':>5} {'CPU s':>6}")
            for a in apps:
                r = [x for x in rs if x["app"] == a]
                nv = [v for x in r for v in x["nav_first"]]
                if not nv:
                    continue
                ns = [v for x in r for v in x["nav_settled"]]
                print(f"{a:9} {len(nv):3d} {med(nv):7.1f} {q(nv, .95):6.1f} {max(nv):6.1f} {med(ns):8.1f} | "
                      f"{med([x['uss_open'] for x in r]):8.0f} {med([x['uss_end'] for x in r]):8.0f} "
                      f"{med([x['uss_peak'] for x in r]):8.0f} {med([x['gpu_end'] or 0 for x in r]):5.0f} "
                      f"{med([x['cpu_s'] for x in r]):6.2f}")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0],
                                 formatter_class=argparse.RawDescriptionHelpFormatter, epilog=__doc__)
    ap.add_argument("what", choices=["startup", "nav", "all", "summary"])
    ap.add_argument("--data", help="test images: a dir with big/ and small/ (see tools/gen-testdata)")
    ap.add_argument("--set", choices=["big", "small", "both"], default="both")
    ap.add_argument("--apps", default=",".join(APPS), help="comma separated subset of " + ",".join(APPS))
    ap.add_argument("--vaimage", default=os.path.join(REPO, "target/release/vaimage"))
    ap.add_argument("--out", help="results dir (default: a new temp dir)")
    ap.add_argument("--runs", type=int, default=10, help="startup runs per app")
    ap.add_argument("--nav-runs", type=int, default=3, help="navigation runs per app")
    ap.add_argument("--steps", type=int, default=15, help="navigation steps per run")
    ap.add_argument("--interval", type=float, default=1.0, help="seconds between navigation steps")
    ap.add_argument("--feh-xinerama", type=int, default=0,
                    help="Xinerama head feh goes fullscreen on; pick the one the Qt apps use")
    ap.add_argument("--no-warmup", action="store_true", help="skip the discarded first launch per app")
    ap.add_argument("--screen", help="WxH device pixels to seed vaimage's remembered screen size with")
    a = ap.parse_args()
    a.apps = [x for x in a.apps.split(",") if x]
    for app in a.apps:
        if app not in APPS:
            ap.error(f"unknown app {app}")
        exe = a.vaimage if app == "vaimage" else app
        if not shutil.which(exe) and not os.access(exe, os.X_OK):
            ap.error(f"{exe} not found")
    if a.what == "summary":
        if not a.out:
            ap.error("summary needs --out")
        summarize(a.out, a.apps)
        return
    if not a.data:
        ap.error("--data is required")
    b = Bench(a)
    print(f"results in {b.out}", flush=True)
    sets = ["big", "small"] if a.set == "both" else [a.set]
    for s in sets:
        if a.what in ("startup", "all"):
            b.startup(s)
        if a.what in ("nav", "all"):
            b.nav(s)
    summarize(b.out, a.apps)


if __name__ == "__main__":
    sys.exit(main())
