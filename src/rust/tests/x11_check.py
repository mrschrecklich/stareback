#!/usr/bin/env python3
"""Run inside the container: the wallpaper on real X screens.

Usage: x11_check.py MODE     with the worktree at /w, the binary as $BIN, a folder /out
- cells: the cell Tk and the Rust program take for the same font and size, 8 to 20 points
- shots: pictures of the views in /out
- cost: processor time of the program and its X server, and memory
- watch: types and clicks with xdotool; what is counted, what is not, and that the helper ends
- control: --stop, --replace, SIGTERM, a second start
- lock: the screen lock, over a real session bus
- cover: what windows cover costs nothing, and is back at once when they go, by whatever way ($STAREBACK_EYES: eyes.pack)
- beside: a window over the eye alone: the program lives on when it goes, and nothing of a scene stands still beside it
- moving [SCENE...]: frames, the longest gap between two and processor time of scenes that move; with $EYES=thousand among the small eyes, with $PICTURES also pictures in
  /out, but taking one holds the X server up for 0.1 s
- edge [SCENE...]: nothing of a scene stays in the part of a line that is left over at the screen's bottom and right
- gone: in scenes without the big eye it goes, and comes back after them
- clicks: the big eye squeezes shut when it is clicked on, and only then
"""
from __future__ import annotations

import ctypes
import json
import os
import re
import signal
import socket
import struct
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

BIN = os.environ.get("BIN", "/cargo/target/release/stareback")
FIX = "/w/tests/fixtures"
FAKE = Path("/tmp/fastfetch")
FAKE.write_text(f"""#!/bin/sh
case "$*" in *"logo none"*|*"-l none"*) cat {FIX}/ff-info-pipe.txt;; *) cat {FIX}/ff-logo-ubuntu.ansi;; esac
""")
FAKE.chmod(0o755)


class Desk:
    def __init__(self, n: int, size="3440x1440", bits="24"):
        self.env = dict(os.environ, DISPLAY=f":{n}", XDG_SESSION_TYPE="x11", HOME=f"/tmp/h{n}",
                        XDG_RUNTIME_DIR=f"/tmp/h{n}", LANG="en_US.UTF-8")
        Path(self.env["HOME"]).mkdir(exist_ok=True)
        self.procs = [subprocess.Popen(["Xvfb", f":{n}", "-screen", "0", f"{size}x{bits}", "-nolisten", "tcp"],
                                       stderr=subprocess.DEVNULL)]
        time.sleep(1.0)
        self.procs.append(subprocess.Popen(["openbox"], env=self.env, stderr=subprocess.DEVNULL))
        time.sleep(0.5)

    def bg(self, *args, **env):
        p = subprocess.Popen([BIN, "--monitor", "primary", "--fastfetch", str(FAKE), *args],
                             env={**self.env, **env}, stderr=subprocess.PIPE, text=True)
        self.procs.append(p)
        return p

    def do(self, *cmd):
        return subprocess.run(cmd, env=self.env, capture_output=True, text=True).stdout

    def close(self):
        for p in reversed(self.procs):
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(4)
                except subprocess.TimeoutExpired:
                    p.kill()
                    print("killed", p.args)

    @property
    def x(self):
        return self.procs[0].pid


def cells():
    d = Desk(100)
    tk = subprocess.run([sys.executable, "-c", """
import tkinter, tkinter.font as f
r = tkinter.Tk()
for s in range(8, 21):
    t = f.Font(root=r, family='DejaVu Sans Mono', size=s)
    print(s, t.measure('M'), t.metrics('linespace'))
"""], env=d.env, capture_output=True, text=True).stdout.split("\n")
    bad = 0
    for line in filter(None, tk):
        size, w, h = line.split()
        p = d.bg("--view", "card", "--font-size", size, "--duration", "0.3")
        said = re.search(r"cell (\d+)x(\d+)", p.communicate(timeout=20)[1] or "")
        ok = said and said.groups() == (w, h)
        bad += not ok
        print(f"{size:>2} pt  Tk {w}x{h}  Rust {'x'.join(said.groups()) if said else '?'}  {'ok' if ok else 'DIFFERS'}")
    d.close()
    return bad


def shots():
    views = sys.argv[2:] or ["card", "hardware", "stats"]

    def one(job):
        n, view = job
        d = Desk(100 + n)
        d.do("xdotool", "mousemove", "2600", "300")
        p = d.bg("--view", view, *(["--no-eye"] if view == "hardware" else []))
        time.sleep(7)
        d.do("import", "-window", "root", f"/out/{view}.png")
        p.terminate()
        print(view, (p.stderr.read() or "").strip().split("\n")[-1])
        d.close()
    with ThreadPoolExecutor() as pool:
        list(pool.map(one, enumerate(views)))


CASES = {
    "one eye, at rest": (), "one eye, moving": ("--simulate-pointer",),
    "thousand, at rest": ("--eyes", "thousand"), "thousand, moving": ("--eyes", "thousand", "--simulate-pointer"),
    "angel": ("--scene", "angel"),
}


def busy(pid) -> float:
    """Processor seconds of all its threads, from the scheduler: finer than the 10 ms ticks."""
    return sum(int(f.read_text().split()[0]) for f in Path(f"/proc/{pid}/task").glob("*/schedstat")) / 1e9


def cost(seconds=25.0):
    view = sys.argv[2] if len(sys.argv) > 2 else "card"
    jobs = list(CASES)
    with ThreadPoolExecutor() as pool:
        desks = dict(zip(jobs, pool.map(lambda i: Desk(100 + i), range(len(jobs)))))
    procs = {j: desks[j].bg("--view", view, *CASES[j]) for j in jobs}
    time.sleep(8)

    def used():
        return {j: (busy(procs[j].pid), busy(desks[j].x), time.monotonic()) for j in jobs}
    a = used()
    time.sleep(seconds)
    b = used()
    print(f"{'view ' + view:<20} {'program %':>10} {'Xvfb %':>8} {'together':>9} {'RSS MiB':>8} {'PSS MiB':>8}")
    for j in jobs:
        prog, x = (100 * (b[j][k] - a[j][k]) / (b[j][2] - a[j][2]) for k in (0, 1))
        mem = open(f"/proc/{procs[j].pid}/smaps_rollup").read()
        rss, pss = (int(re.search(rf"^{k}: +(\d+)", mem, re.M).group(1)) / 1024 for k in ("Rss", "Pss"))
        print(f"{j:<20} {prog:10.3f} {x:8.3f} {prog + x:9.3f} {rss:8.1f} {pss:8.1f}")
    for d in desks.values():
        d.close()


MOVING = ("achievement angel back-chaos brain-fire crawl dvd eye-leak kill-zoom machine-vision melt moorhuhn pong same-procedure "
          "sauron snake static sunglasses t-rex tetris the-line wave").split()


def moving():
    """Four at a time: more would measure how they disturb each other. The start does not count."""
    def one(job):
        n, name = job
        d = Desk(100 + n)
        d.do("xdotool", "mousemove", "2600", "300")
        p = d.bg("--scene", name, "--weirdness", "odd", "--eyes", os.environ.get("EYES", "one"), "--duration", "9")
        time.sleep(3)
        a = busy(p.pid), busy(d.x), time.monotonic()
        time.sleep(3.5)
        b = busy(p.pid), busy(d.x), time.monotonic()
        if os.environ.get("PICTURES"):
            d.do("import", "-window", "root", f"/out/moving-{name}.png")
        said = p.communicate(timeout=20)[1]
        d.close()
        frames, eye, gap = (int(re.search(w, said).group(1)) for w in (r"(\d+) frames drawn", r"(\d+) eye frames", r"longest gap (\d+)"))
        prog, x = (100 * (b[k] - a[k]) / (b[2] - a[2]) for k in (0, 1))
        return f"{name:<16} {frames:6} {eye:6} {gap:5} ms {prog:7.1f} % {x:7.1f} %" + ("  FAILED" if "failed" in said else "")
    print(f"{'scene, 9 s':<16} {'frames':>6} {'eye':>6} {'gap':>8} {'program':>9} {'Xvfb':>9}")
    with ThreadPoolExecutor(4) as pool:
        for line in pool.map(one, enumerate(sys.argv[2:] or MOVING)):
            print(line, flush=True)


def edge():
    """What is drawn there is seen only when the X server shows the place again, as xrefresh makes it."""
    names = sys.argv[2:] or "crawl dvd melt moorhuhn wave tetris back-chaos the-line".split()

    def one(job):
        n, name = job
        w, h = 3437, 1433  # no whole number of cells
        d = Desk(n, f"{w}x{h}")
        p = d.bg("--view", "card", "--scene", name, "--weirdness", "unhinged", "--eyes", "thousand", "--duration", "22")
        parts = []
        for _ in range(4):
            time.sleep(4.5)
            subprocess.run(["xrefresh"], env=d.env, check=True)
            time.sleep(0.3)
            parts.append(subprocess.run(["import", "-window", "root", "-depth", "8", "rgb:-"], env=d.env, capture_output=True, check=True).stdout)
        cw, ch = map(int, re.search(r"cell (\d+)x(\d+)", p.communicate(timeout=20)[1]).groups())
        d.close()
        worst = 0
        for px in parts:
            assert len(px) == w * h * 3 and len(set(px[:w * 3 * (h - h % ch)])) > 9, "no picture of the wallpaper"
            row = lambda y, x: px[(y * w + x) * 3:(y * w + w) * 3]  # noqa: E731
            rest = b"".join([row(y, 0) for y in range(h // ch * ch, h)] + [row(y, w // cw * cw) for y in range(h)])
            bg = b"\x0b\x0e\x14"
            worst = max(worst, sum(rest[i:i + 3] != bg for i in range(0, len(rest), 3)))
        print(f"{name:<14} {h % ch} rows and {w % cw} columns of pixels left over: {worst} with something in them  {'ok' if not worst else 'BAD'}")
        return bool(worst) or not (h % ch and w % cw)
    with ThreadPoolExecutor(4) as pool:
        return sum(pool.map(one, zip(range(100, 200), names)))


def watch_one(n, mode, title, counted):
    d, problems = Desk(n, "1920x1080"), []
    win = subprocess.Popen([sys.executable, "-c", "import tkinter as t; r=t.Tk(className='firefox');"
                            f"r.title({title!r}); r.geometry('400x300+100+100'); r.mainloop()"], env=d.env)
    d.procs.append(win)
    time.sleep(1)
    p = d.bg("--view", "card", "--view", "you", "--watch", mode, "--facts", "true")
    time.sleep(4)
    kids = d.do("pgrep", "-P", str(p.pid)).split()
    if len(kids) != 1:
        problems.append(f"helpers: {kids}")
    d.do("xdotool", "mousemove", "300", "250", "click", "1", "click", "1", "click", "4", "click", "5")
    time.sleep(0.5)
    d.do("xdotool", "type", "--delay", "30", "hello world")
    time.sleep(3)
    p.send_signal(signal.SIGTERM)
    try:
        p.wait(5)
    except subprocess.TimeoutExpired:
        problems.append("did not stop on SIGTERM")
    file = Path(d.env["HOME"], ".local/share/stareback/state.json")
    text = file.read_text()
    s = json.loads(text)
    print(mode, title, "counted:", s["today"], s["apps"], oct(file.stat().st_mode)[-3:])
    if s["today"]["keys"] != 11 or s["today"]["clicks"] != 2:
        problems.append(f"11 keys and 2 clicks made, counted {s['today']}")
    if counted != any("firefox" in a.lower() for a in s["apps"]):
        problems.append(f"programs seen: {s['apps']}")
    if "diary" in text or "hello" in text or "Example" in text:
        problems.append("a title or typed text is in the state file")
    if file.stat().st_mode & 0o777 != 0o600:
        problems.append("the state file is open to others")
    time.sleep(0.5)
    if kids and Path(f"/proc/{kids[0]}").exists():
        problems.append("the helper outlived the wallpaper")
    # and when the wallpaper is killed outright
    p = d.bg("--view", "card", "--watch", mode)
    time.sleep(2)
    kids = d.do("pgrep", "-P", str(p.pid)).split()
    p.kill()
    p.wait()
    time.sleep(0.5)
    if not kids or any(Path(f"/proc/{k}").exists() and " Z " not in open(f"/proc/{k}/stat").read() for k in kids):
        problems.append(f"the helper {kids} outlived a killed wallpaper")
    d.close()
    return problems


def watch():
    cases = [(100 + i, *c) for i, c in enumerate((
        ("full", "diary - Example — Mozilla Firefox", True), ("basic", "diary - Example — Mozilla Firefox", True),
        ("full", "diary — Mozilla Firefox Privater Modus", False), ("basic", "diary — Mozilla Firefox Privater Modus", False)))]
    with ThreadPoolExecutor() as pool:
        problems = [p for r in pool.map(lambda c: watch_one(*c), cases) for p in r]
    print("\n".join(["PROBLEMS", *problems]) if problems else "ok: Watch counts and forgets as it should")
    return len(problems)



class Saver:
    """GNOME's screensaver on a session bus, as far as the wallpaper asks it: GetActive and
    ActiveChanged. Speaks the bus's wire format itself; the container has no library for it."""

    def __init__(self, path):
        import threading
        self.active, self.asked, self.serial = False, 0, 0
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(path)
        self.s.sendall(b"\0AUTH EXTERNAL " + str(os.getuid()).encode().hex().encode() + b"\r\n")
        self.s.recv(4096)
        self.s.sendall(b"BEGIN\r\n")
        bus = {1: ("o", "/org/freedesktop/DBus"), 2: ("s", "org.freedesktop.DBus"), 6: ("s", "org.freedesktop.DBus")}
        self.send(1, {**bus, 3: ("s", "Hello")})
        name = b"org.gnome.ScreenSaver"
        self.send(1, {**bus, 3: ("s", "RequestName"), 8: ("g", "su")},
                  struct.pack("<I", len(name)) + name + b"\0" * 3 + struct.pack("<I", 0))
        threading.Thread(target=self.serve, daemon=True).start()

    def send(self, kind, fields, body=b""):
        self.serial += 1
        out = b""
        for code, (sig, v) in fields.items():
            out += b"\0" * (-len(out) % 8) + bytes([code, 1]) + sig.encode() + b"\0"
            if sig == "u":
                out += struct.pack("<I", v)
            elif sig == "g":
                out += bytes([len(v)]) + v.encode() + b"\0"
            else:
                out += struct.pack("<I", len(v)) + v.encode() + b"\0"
        head = struct.pack("<cBBBIII", b"l", kind, 0, 1, len(body), self.serial, len(out))
        self.s.sendall(head + out + b"\0" * (-len(out) % 8) + body)

    def serve(self):
        buf = b""
        while True:
            buf += self.s.recv(65536) or sys.exit()
            while len(buf) >= 16:
                kind, body, serial, fields = buf[1], *struct.unpack("<III", buf[4:16])
                n = (16 + fields + 7) // 8 * 8 + body
                if len(buf) < n:
                    break
                message, buf = buf[:n], buf[n:]
                if kind == 1 and b"GetActive" in message:
                    self.asked += 1
                    sender = re.search(rb"\x07\x01s\0....([^\0]+)", message, re.S).group(1).decode()
                    self.send(2, {5: ("u", serial), 6: ("s", sender), 8: ("g", "b")}, struct.pack("<I", self.active))

    def set(self, active, tell=True):
        self.active = active
        if tell:
            self.send(4, {1: ("o", "/org/gnome/ScreenSaver"), 2: ("s", "org.gnome.ScreenSaver"),
                          3: ("s", "ActiveChanged"), 8: ("g", "b")}, struct.pack("<I", active))


def lock():
    """A locked screen stops everything, and what is typed meanwhile is not counted."""
    d, problems = Desk(100, "1920x1080"), []

    def check(what, ok):
        print("ok " if ok else "BAD", what)
        if not ok:
            problems.append(what)
    path = "/tmp/h100/bus"
    d.procs.append(subprocess.Popen(["dbus-daemon", "--session", "--nofork", f"--address=unix:path={path}"]))
    time.sleep(0.5)
    env = {"DBUS_SESSION_BUS_ADDRESS": f"unix:path={path}"}
    alone = d.bg("--duration", "3", "--view", "stats", **env)
    check("a bus without a screensaver: it runs", alone.wait(9) == 0)
    saver = Saver(path)
    p = d.bg("--view", "stats", "--simulate-pointer", "--watch", "basic", **env)

    def used(seconds):
        a = busy(p.pid)
        time.sleep(seconds)
        return 100 * (busy(p.pid) - a) / seconds
    time.sleep(4)
    check(f"it asked {saver.asked} times", saver.asked > 0)
    awake = used(3)
    d.do("xdotool", "type", "--delay", "30", "before")
    time.sleep(2.2)
    saver.set(True)
    time.sleep(0.5)
    d.do("import", "-window", "root", "/tmp/a.png")
    d.do("xdotool", "type", "--delay", "30", "secret")
    asleep = used(6)
    d.do("import", "-window", "root", "/tmp/b.png")
    check(f"told of the lock it stops: {awake:.2f} % before, {asleep:.2f} % locked", asleep < awake / 3)
    same = subprocess.run(["compare", "-metric", "AE", "/tmp/a.png", "/tmp/b.png", "null:"], capture_output=True, text=True)
    check(f"and draws nothing: {same.stderr.strip()} pixels differ", same.stderr.strip() == "0")
    saver.set(False, tell=False)        # the signal got lost: the next question finds out
    time.sleep(6)
    again = used(3)
    for k in range(12):                 # unlocked right after the last key, at other parts of the second
        saver.set(True)
        time.sleep(1.2 + k * 0.083)
        d.do("xdotool", "type", "--delay", "10", "password")
        saver.set(False)
        time.sleep(2.2)
    check(f"and goes on: {again:.2f} %", again > awake / 2)
    d.do("xdotool", "type", "--delay", "30", "xy")
    time.sleep(2.2)
    p.terminate()
    p.wait(5)
    keys = json.loads(Path("/tmp/h100/.local/share/stareback/state.json").read_text())["today"]["keys"]
    check(f"8 keys typed while awake, 102 while locked: {keys} counted", keys == 8)
    err = p.stderr.read()
    check("nothing failed: " + err.strip(), "failed" not in err)
    d.close()
    return len(problems)


def clicks():
    """How much of the eye's white is seen, before and after a click on it."""
    def one(n, level, cover, hurts):
        d = Desk(n, "1920x1080")
        d.do("xsetroot", "-solid", "#0b0e14")
        d.do("xdotool", "mousemove", "960", "1000")
        p = d.bg("--view", "card", "--weirdness", level)
        time.sleep(4)
        shot = f"/tmp/clicks-{n}.ppm"

        def white():
            """The bright grey pixels left of the panel: the big eye's own."""
            d.do("import", "-window", "root", "-crop", "720x1080+0+0", "+repage", "-depth", "8", shot)
            data = Path(shot).read_bytes()[-720 * 1080 * 3:]
            px = zip(data[::3], data[1::3], data[2::3])
            return [i for i, (r, g, b) in enumerate(px) if r > 150 and max(r, g, b) - min(r, g, b) < 12]
        first = white()
        x, y = (sorted(f(i) for i in first)[len(first) // 2] for f in (lambda i: i % 720, lambda i: i // 720))
        if cover:
            d.procs.append(subprocess.Popen(
                [sys.executable, "-c", f"import tkinter as t; r=t.Tk(); r.geometry('60x30+{x - 30}+{y - 40}'); r.mainloop()"], env=d.env))
            time.sleep(1.5)
        d.do("xdotool", "mousemove", str(x), str(y))
        time.sleep(1.2)
        before = max(len(white()) for _ in range(3))
        d.do("xdotool", "click", "1")
        time.sleep(0.12)
        after = len(white())
        time.sleep(4)
        later = max(len(white()) for _ in range(3))
        p.terminate()
        said = p.communicate()[1].strip()[-120:]
        d.close()
        ok = (after < 0.35 * before) == hurts and later > 0.6 * before
        print(f"{level}{', a window over it' if cover else ''}: white {before} -> {after} -> {later}  {'ok' if ok else 'BAD: ' + said}")
        return not ok
    with ThreadPoolExecutor() as pool:
        return sum(pool.map(lambda c: one(*c), ((100, "subtle", False, True), (101, "off", False, False), (102, "subtle", True, False))))


class Pixels(ctypes.Structure):
    _fields_ = [("w", ctypes.c_int), ("h", ctypes.c_int), ("x", ctypes.c_int), ("format", ctypes.c_int), ("data", ctypes.c_void_p),
                ("orders", ctypes.c_int * 5), ("line", ctypes.c_int)]


class Eyes:
    """Looks at one part of a screen, some hundred times a second."""
    def __init__(self, display, area):
        self.x = ctypes.CDLL("libX11.so.6")
        self.x.XOpenDisplay.restype = self.x.XDefaultRootWindow.restype = ctypes.c_void_p
        self.x.XGetImage.restype = ctypes.POINTER(Pixels)
        self.d, self.area = ctypes.c_void_p(self.x.XOpenDisplay(display.encode())), area
        self.root = ctypes.c_void_p(self.x.XDefaultRootWindow(self.d))

    def see(self) -> bytes:
        x, y, w, h = self.area
        im = self.x.XGetImage(self.d, self.root, x, y, w, h, ctypes.c_ulong(0xFFFFFFFF), 2)
        data = ctypes.string_at(im.contents.data, im.contents.line * h)
        self.x.XDestroyImage(im)
        return data


# a window that does what it is told, a line at a time
WINDOW = """
import sys, threading, tkinter as t
r = t.Tk(); r.title('over it'); r.configure(bg='#336699'); r.geometry(sys.argv[1])
def hear():
    for line in sys.stdin:
        r.after(0, lambda l=line: (exec(l), r.update()))
threading.Thread(target=hear, daemon=True).start(); r.mainloop()
"""


def cover():
    size = (1920, 1080)
    over, aside = "%dx%d+0+0" % size, "300x200+0+0"
    # some tools make the window manager's frame see-through, not the window; seen by the look every 2 s
    sheer = "import subprocess as s; s.run(['xprop', '-id', r.wm_frame(), '-f', '_NET_WM_WINDOW_OPACITY', '32c', %s, '_NET_WM_WINDOW_OPACITY'%s])"
    # KDE's window manager has one more window round the frame: here the frame is put into one
    outer = ("r.o = t.Toplevel(r); r.o.overrideredirect(1); r.o.geometry('%s'); r.o.update(); import subprocess as s; "
             "s.run(['xdotool', 'windowreparent', str(int(r.wm_frame(), 16)), str(r.o.winfo_id())]); " % over)
    # the way it is uncovered; and how it is covered again
    ways = {
        "moved away": (f"r.geometry('{aside}')", f"r.geometry('{over}')"),
        "minimised": ("r.iconify()", "r.deiconify()"),
        "withdrawn": ("r.withdraw()", "r.deiconify()"),
        "see-through": ("r.attributes('-alpha', 0.5)", "r.attributes('-alpha', 1.0)"),
        "see-through frame": (sheer % ("'-set'", ", '0x7fffffff'"), sheer % ("'-remove'", "")),
        "other workspace": (("xdotool", "set_desktop", "1"), ("xdotool", "set_desktop", "0")),
        "see-through outside": (outer + (sheer % ("'-set'", ", '0x7fffffff'")).replace("r.wm_frame()", "hex(r.o.winfo_id())"),
                                (sheer % ("'-remove'", "")).replace("r.wm_frame()", "hex(r.o.winfo_id())")),
        "closed": ("r.destroy()", None),
    }

    def one(n, name, args, some):
        real = "--scene" in args
        d, bad = Desk(n, "%dx%d" % size), []
        d.do("xdotool", "set_num_desktops", "2")
        p = d.bg("--simulate-pointer", *args)
        time.sleep(7)
        eyes = Eyes(f":{n}", some)

        def share(seconds):
            a, t = busy(p.pid), time.monotonic()
            time.sleep(seconds)
            return 100 * (busy(p.pid) - a) / (time.monotonic() - t)
        free = share(5)
        # how long it stands still by itself, looking as far to the side as it can
        pause, last, since, end = 0.0, eyes.see(), time.monotonic(), time.monotonic() + 7
        while time.monotonic() < end:
            if (new := eyes.see()) != last:
                pause, last, since = max(pause, time.monotonic() - since), new, time.monotonic()
            time.sleep(0.002)
        if real and free < 5:
            bad.append(f"{name}: there is none")
        w = subprocess.Popen([sys.executable, "-c", WINDOW, over], env=d.env, stdin=subprocess.PIPE, text=True)
        d.procs.append(w)
        time.sleep(2)
        covered = share(8)
        ok = covered < 0.5
        print(f"{name:<22} {free:6.2f} % of a core, covered {covered:5.2f} %  {'ok' if ok else 'BAD'}; by itself it stands still for {1000 * pause:.0f} ms")
        bad += [] if ok else [name]

        def tell(what):
            if isinstance(what, tuple):
                d.do(*what)
            else:
                w.stdin.write(what + "\n")
                w.stdin.flush()
        # a character eye that rests looks for the cursor five times a second
        for way, (off, on) in ways.items():
            under, t0 = eyes.see(), time.monotonic()
            tell(off)
            old = eyes.see()
            # half see-through it stays blue without a compositor: there only the work tells
            if way.startswith("see-through"):
                time.sleep(0.5 if way == "see-through" else 2.5)
                ms = share(2)
                ok = ms > 0.3 * free
                print(f"  {way:<18} {ms:6.2f} % of a core again  {'ok' if ok else 'BAD'}")
            else:
                while (old := eyes.see()) == under and time.monotonic() < t0 + 3:
                    time.sleep(0.002)
                gone = time.monotonic()
                while eyes.see() == old and time.monotonic() < gone + 5:
                    time.sleep(0.002)
                ms = 1000 * (time.monotonic() - gone)
                ok = ms < (1000 * pause if real else 200) + 50
                print(f"  {way:<18} it moves again after {ms:4.0f} ms  {'ok' if ok else 'BAD'}")
            bad += [] if ok else [f"{name}, {way}"]
            if on:
                tell(on)
                time.sleep(3 if way in ("see-through frame", "see-through outside") else 1.5)
                again = share(1.5)
                if again > 1.0:
                    bad.append(f"{name}, covered again after {way}: {again:.2f} %")
        if p.poll() is not None:
            bad.append(f"{name}: the program ended by itself, exit {p.returncode}")
        p.terminate()
        said = p.communicate(timeout=9)[1]
        if "panick" in said or "failed" in said:
            bad.append(said)
        d.close()
        return bad
    eye = (560, 440, 260, 200)
    cases = (("one eye", ("--view", "card"), eye), ("many eyes", ("--view", "stats", "--eyes", "thousand", "--weirdness", "unhinged"), eye),
             ("a real eye", ("--view", "card", "--scene", "real-changing", "--eyes", "thousand", "--weirdness", "unhinged"), eye))
    with ThreadPoolExecutor() as pool:
        bad = sum(pool.map(lambda c: one(100 + c[0], *c[1]), enumerate(cases)), [])
    print("\n".join(["BAD:", *bad]) if bad else "ok")
    return len(bad)


def beside():
    """A window over the eye alone: the program lives on when it goes, and nothing stands still beside it."""
    def over(d, where):
        w = subprocess.Popen([sys.executable, "-c", WINDOW, where], env=d.env, stdin=subprocess.PIPE, text=True)
        d.procs.append(w)
        return w

    def first_light(n, after):
        # the big eye is covered before it shone, the small ones are not
        d = Desk(n)
        p = d.bg("--view", "card", "--scene", "real-changing", "--weirdness", "unhinged", "--simulate-pointer")
        time.sleep(after)
        w = over(d, "2560x1400+0+0")
        time.sleep(24)
        w.terminate()
        time.sleep(3)
        ok = p.poll() is None
        print(f"covered after {after} s, before its light: {'lives on, ok' if ok else 'ENDED ' + p.stderr.read()[-200:]}")
        d.close()
        return [] if ok else [f"ended, {after}"]

    def left_behind(n, scene, level):
        # beside the window the scene's eye comes and goes
        d = Desk(n)
        d.bg("--view", "card", "--scene", scene, "--weirdness", level)
        w = over(d, "520x620+925+350")
        eyes, seen, end = Eyes(f":{n}", (700, 500, 200, 300)), set(), time.monotonic() + 24
        time.sleep(2)
        blank = eyes.see()
        while time.monotonic() < end:
            seen.add((new := eyes.see()) == blank)
            last = new if new != blank else None
            time.sleep(0.05)
        # it may be in the middle of it now: wait for the pause
        end = time.monotonic() + 12
        while last and time.monotonic() < end:
            last = None if eyes.see() == blank else last
            time.sleep(0.05)
        ok = len(seen) == 2 and not last
        print(f"{scene} beside a window over the eye: {'comes and goes, ok' if ok else f'BAD {seen} {bool(last)}'}")
        w.terminate()
        d.close()
        return [] if ok else [scene]
    with ThreadPoolExecutor() as pool:
        jobs = [pool.submit(first_light, 110 + k, t) for k, t in enumerate((0.7, 1.0, 1.3))]
        jobs += [pool.submit(left_behind, 120, "kill-zoom", "haunted")]
        bad = sum((j.result() for j in jobs), [])
    print("ok" if not bad else f"BAD: {bad}")
    return len(bad)


def gone():
    """Bright grey left of the panel is the big eye's white. The scene begins at once and again 3 s after its
    end: between two rounds the eye is there, during the second it is not, then it is there again."""
    def one(n, scene, length):
        d = Desk(n, "1920x1080")
        d.do("xdotool", "mousemove", "1500", "900")
        p = d.bg("--view", "card", "--scene", scene, "--weirdness", "subtle", "--eyes", "one")
        seen, end = [], time.monotonic() + 2 * length + 11
        while time.monotonic() < end:
            data = subprocess.run(["import", "-window", "root", "-crop", "720x1080+0+0", "+repage", "-depth", "8", "rgb:-"],
                                  env=d.env, capture_output=True).stdout
            px = zip(data[::3], data[1::3], data[2::3])
            seen.append((time.monotonic(), sum(r > 150 and max(r, g, b) - min(r, g, b) < 12 for r, g, b in px)))
            time.sleep(0.1)
        most = max(w for _, w in seen)
        went = next((t for t, w in seen if w > most / 2), 0)                # it is there
        away = [t for t, w in seen if t > went and w < most / 50]
        back = [t for t, w in seen if away and t > away[0] and w > most / 2]
        long = back[0] - away[0] if back else 0
        ok = most > 500 and abs(long - length) < 1.5 and p.poll() is None
        p.terminate()
        said = p.communicate(timeout=9)[1].strip()
        d.close()
        print(f"{scene}: {most} bright pixels, gone for {long:.1f} s of {length}  {'ok' if ok else 'BAD'}; {said}")
        return not ok
    with ThreadPoolExecutor() as pool:
        return sum(pool.map(lambda c: one(*c), ((100, "over-9000", 5), (101, "wake-up", 12))))


def control():
    d, problems = Desk(100, "1920x1080"), []

    def check(what, ok):
        print("ok " if ok else "BAD", what)
        if not ok:
            problems.append(what)

    def run(*args):
        return subprocess.run([BIN, *args], env=d.env, capture_output=True, text=True, timeout=20)

    check("--stop without an instance: 1", run("--stop").returncode == 1)
    p = d.bg()
    time.sleep(3)
    check("it runs", p.poll() is None)
    second = run()
    check("a second start is refused: " + second.stderr.strip(), second.returncode == 1)
    q = d.bg("--replace")
    time.sleep(3)
    check("--replace ends the first and starts", p.poll() == 0 and q.poll() is None)
    check("--stop ends it", run("--stop").returncode == 0 and q.wait(5) == 0)
    names = d.do("ls", d.env["XDG_RUNTIME_DIR"]).split()
    check(f"no pidfile stays: {names}", "stareback.pid" not in names)
    q = d.bg("--duration", "2")
    check("--duration ends it", q.wait(8) == 0)
    # stacking: under a normal window
    win = subprocess.Popen([sys.executable, "-c", "import tkinter as t; r=t.Tk(); r.title('normal'); r.mainloop()"], env=d.env)
    d.procs.append(win)
    time.sleep(1)
    q = d.bg()
    time.sleep(2)
    order = [d.do("xprop", "-id", w, "WM_NAME").strip() for w in
             re.findall(r"0x[0-9a-f]+", d.do("xprop", "-root", "_NET_CLIENT_LIST_STACKING"))]
    check(f"beneath the normal window: {order}", len(order) == 2 and "stareback" in order[0])
    # its X server goes away
    os.kill(d.x, signal.SIGTERM)
    check("it ends when the X server does", q.wait(8) == 1)
    print(q.stderr.read())
    d.close()
    return len(problems)


if __name__ == "__main__":
    sys.exit({"cells": cells, "cost": cost, "watch": watch, "shots": shots, "control": control, "lock": lock, "clicks": clicks, "cover": cover, "beside": beside, "edge": edge, "gone": gone, "moving": moving}[sys.argv[1]]() or 0)
