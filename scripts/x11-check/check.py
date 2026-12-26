#!/usr/bin/env python3
"""Run inside the stareback-x11 container (README.md here says how). For each
window manager, start a virtual X screen (one monitor: Xvfb ignores `xrandr --setmonitor`, so
monitor offsets are checked on real hardware and in the unit tests instead), a normal window and
stareback, then check that the background sits below the normal window and covers exactly the
monitor. Screenshots go to /out. Exit status 1 if any window manager fails a check.

Usage: check.py [WM ...]  (default: openbox xfwm4 metacity marco)
"""
from __future__ import annotations

import os
import re
import subprocess
import sys
import time

WMS = {"openbox": ["openbox"], "xfwm4": ["xfwm4"], "metacity": ["metacity"],
       "marco": ["marco", "--no-composite"]}
SCREEN = (1920, 1080)
BIN = os.environ["BIN"]                  # the wallpaper's program
os.environ["DISPLAY"] = ":99"            # for xprop/xwininfo/import below


def sh(*cmd, **kw) -> str:
    return subprocess.run(cmd, capture_output=True, text=True, **kw).stdout


def stacking() -> list[int]:
    out = sh("xprop", "-root", "_NET_CLIENT_LIST_STACKING")
    return [int(x, 16) for x in re.findall(r"0x[0-9a-f]+", out)]


def name(wid: int) -> str:
    m = re.search(r'WM_NAME\(\w+\) = "(.*)"', sh("xprop", "-id", hex(wid), "WM_NAME"))
    return m.group(1) if m else ""


def geometry(wid: int) -> tuple[int, int, int, int]:
    out = sh("xwininfo", "-id", hex(wid))
    get = lambda key: int(re.search(rf"{key}:\s+(-?\d+)", out).group(1))  # noqa: E731
    return get("Width"), get("Height"), get("Absolute upper-left X"), get("Absolute upper-left Y")


def check(wm: str) -> list[str]:
    problems = []
    env = dict(os.environ, DISPLAY=":99", XDG_SESSION_TYPE="x11", HOME=f"/tmp/home-{wm}")
    os.makedirs(env["HOME"], exist_ok=True)
    xvfb = subprocess.Popen(["Xvfb", ":99", "-screen", "0", f"{SCREEN[0]}x{SCREEN[1]}x24",
                             "-nolisten", "tcp"], stderr=subprocess.DEVNULL)
    time.sleep(1.0)
    procs = [xvfb]
    try:
        w, h, x, y = SCREEN[0], SCREEN[1], 0, 0
        # a session bus, as a real session has: xfwm4 and marco need it for their settings
        bus = sh("dbus-launch", "--sh-syntax", env=env)
        for key in ("DBUS_SESSION_BUS_ADDRESS", "DBUS_SESSION_BUS_PID"):
            m = re.search(rf"{key}='?([^';]+)", bus)
            if m:
                env[key] = m.group(1)
        procs.append(subprocess.Popen(WMS[wm], env=env, stdout=subprocess.DEVNULL,
                                      stderr=subprocess.DEVNULL))
        time.sleep(1.5)
        normal = ("import tkinter as tk; r = tk.Tk(); r.title('normal window'); "
                  "r.geometry('700x400+600+300'); "
                  "tk.Label(r, text='a normal window', bg='#3465a4', fg='white').pack(fill='both', expand=True); "
                  "r.after(30000, r.destroy); r.mainloop()")
        procs.append(subprocess.Popen([sys.executable, "-c", normal], env=env))
        time.sleep(1.0)
        bg = subprocess.Popen([BIN, "--monitor", "primary",
                               "--duration", "12"], env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, text=True)
        procs.append(bg)
        time.sleep(7.0)
        order = [(wid, name(wid)) for wid in stacking()]
        names = [n for _, n in order]
        print(f"  {wm}: stacking bottom->top: {names}")
        if "normal window" not in names:
            problems.append("the normal window is not managed, so the order proves nothing")
        if "stareback" not in names:
            problems.append("stareback window not managed (not in the client list)")
        elif "normal window" in names and names.index("stareback") > names.index("normal window"):
            problems.append("stareback is above the normal window")
        wid = next((wid for wid, n in order if n == "stareback"), None)
        if wid:
            got = geometry(wid)
            print(f"  {wm}: geometry {got[0]}x{got[1]}+{got[2]}+{got[3]}")
            if got != (w, h, x, y):
                problems.append(f"geometry {got} is not the monitor {(w, h, x, y)}")
        subprocess.run(["import", "-window", "root", f"/out/desktop-{wm}.png"], env=env)
        out, err = bg.communicate(timeout=20)
        if bg.returncode != 0:
            problems.append(f"exit {bg.returncode}: {err.strip()[-300:]}")
        else:
            print(f"  {wm}: {err.strip().splitlines()[-1]}")
    finally:
        for p in reversed(procs):
            p.terminate()
        for p in procs:
            try:
                p.wait(timeout=5)
            except subprocess.TimeoutExpired:
                p.kill()
    return problems


def main() -> int:
    failed = 0
    for wm in sys.argv[1:] or list(WMS):
        print(f"== {wm}")
        problems = check(wm)
        for p in problems:
            print(f"  {wm}: PROBLEM: {p}")
        print(f"  {wm}: {'ok' if not problems else 'FAILED'}")
        failed += bool(problems)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
