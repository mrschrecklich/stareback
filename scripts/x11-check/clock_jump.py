#!/usr/bin/env python3
"""Run inside the stareback-x11 container (README.md here says how). Sets the
wall clock back one hour under a running stareback, as network time sync does after a boot
with the clock chip an hour ahead (seen on 2026-12-11), and checks that it keeps going.

libfaketime fakes the wall clock of the background's process only (the monotonic clock stays
real): it reads the offset from a file on every call, so writing `-3600` there moves the clock
back mid-run. Tk 8.6 times its `after` callbacks by the wall clock, so a program driven by
`after` freezes for an hour at that moment.

Checks, after the jump:
1. the stats view's clock still redraws: the window's pixels change within 4 seconds;
2. `stareback --stop` ends it within 5 seconds;
3. a run with `--duration 10` ends by itself, though its wall clock went back meanwhile;
4. the settings window goes on: the eye in its miniature still follows the cursor.

How fast SIGTERM is handled is not checked here: with the signal's wake-up removed, three
SIGTERMs still ended it in 31-215 ms in this container, as fast as with it, so a latency check
could not tell the two apart.

`clock_jump.py wallpaper` makes only checks 1 to 3, `clock_jump.py settings` only 4: the two can run
at the same time in two containers. Exit status 1 if a check fails. Screenshots go to /out.
"""
from __future__ import annotations

import os
import re
import subprocess
import sys
import time

LIB = "/usr/lib/x86_64-linux-gnu/faketime/libfaketime.so.1"
OFFSET = "/tmp/faketime-offset"
BIN = os.environ["BIN"]                  # the wallpaper's program
os.environ["DISPLAY"] = ":99"


def sh(*cmd, **kw) -> str:
    return subprocess.run(cmd, capture_output=True, text=True, **kw).stdout


def window() -> str | None:
    tree = sh("xwininfo", "-root", "-tree")
    m = re.search(r'(0x[0-9a-f]+) "stareback": \("stareback"', tree)
    return m.group(1) if m else None


def shot(wid: str, path: str) -> bytes:
    subprocess.run(["import", "-window", wid, path], check=True)
    return subprocess.run(["convert", path, "-depth", "8", "rgb:-"], capture_output=True,
                          check=True).stdout


def changes(wid: str, tag: str, seconds: float = 4.0) -> bool:
    """Do the window's pixels change within `seconds`?"""
    first = shot(wid, f"/out/clock-{tag}-0.png")
    deadline = time.monotonic() + seconds
    k = 0
    while time.monotonic() < deadline:
        time.sleep(0.5)
        k += 1
        if shot(wid, f"/out/clock-{tag}-{k}.png") != first:
            return True
    return False


def set_offset(text: str) -> None:
    with open(OFFSET, "w") as f:
        f.write(text + "\n")


def start(env: dict, *extra: str) -> subprocess.Popen:
    """Its output goes to /out/run-<n>.log: an unread pipe would block it once full."""
    start.n = getattr(start, "n", 0) + 1
    log = open(f"/out/run-{start.n}.log", "w")
    p = subprocess.Popen([BIN, "--view", "stats", "--no-eye",
                          *extra], env=env, stdout=log, stderr=subprocess.STDOUT)
    p.log = log.name
    return p


def tail(p: subprocess.Popen, lines: int = 8) -> str:
    with open(p.log) as f:
        return "".join(f.readlines()[-lines:]).rstrip()


def wallpaper(plain: dict, faked: dict, procs: list) -> list[str]:
    """Checks 1 to 3."""
    problems = []
    # 1 and 2: keeps drawing after the jump, and --stop ends it
    set_offset("+0")
    bg = start(faked)
    procs.append(bg)
    time.sleep(4.0)
    wid = window()
    if wid is None:
        problems.append("no stareback window")
    else:
        print(f"before the jump: pixels change: {changes(wid, 'before')}")
        set_offset("-3600")
        time.sleep(1.5)                     # the callbacks pending at the jump fall due
        moving = changes(wid, "after")
        print(f"after the jump:  pixels change: {moving}")
        if not moving:
            problems.append("frozen after the wall clock went back one hour")
    sh(BIN, "--stop", env=plain)
    try:
        bg.wait(timeout=5)
        print(f"--stop: ended, exit {bg.returncode}")
        if bg.returncode != 0:
            problems.append(f"--stop: exit {bg.returncode}, not a clean end on SIGTERM; "
                            f"its output:\n{tail(bg)}")
    except subprocess.TimeoutExpired:
        problems.append("--stop did not end it within 5 seconds")
        bg.kill()

    # 3: --duration still ends it, the wall clock going back meanwhile
    set_offset("+0")
    t0 = time.monotonic()
    bg = start(faked, "--duration", "10")
    procs.append(bg)
    time.sleep(4.0)
    set_offset("-3600")
    try:
        bg.wait(timeout=15)
        print(f"--duration 10: ended after {time.monotonic() - t0:.1f} s, exit {bg.returncode}")
    except subprocess.TimeoutExpired:
        problems.append("--duration 10 did not end it within 19 seconds")
        bg.kill()
    return problems


def settings_window(faked: dict, procs: list) -> list[str]:
    """Check 4. $SRC: the folder of the settings window's program."""
    set_offset("+0")
    # read anew once a second: with no cache every look at the clock costs so much that the window
    # does not even open
    env = dict(faked, FAKETIME_CACHE_DURATION="1", PYTHONPATH=os.environ.get("SRC", "/w/src"),
               XDG_RUNTIME_DIR=faked["HOME"])
    del env["FAKETIME_NO_CACHE"]
    with open("/out/run-settings.log", "w") as log:
        procs.append(subprocess.Popen([sys.executable, "-B", "-m", "stareback.settings_tk"], env=env,
                                      stdout=log, stderr=subprocess.STDOUT))
    time.sleep(4.0)
    wid = sh("xdotool", "search", "--name", "^stareback settings$").split()
    if not wid:
        return ["no settings window"]

    def follows(tag: str) -> bool:
        sh("xdotool", "mousemove", "10", "10")
        time.sleep(1.5)
        first = shot(wid[0], f"/out/settings-{tag}-0.png")
        sh("xdotool", "mousemove", "1270", "700")
        time.sleep(1.5)
        return shot(wid[0], f"/out/settings-{tag}-1.png") != first
    before = follows("before")
    set_offset("-3600")
    time.sleep(3.0)
    after = follows("after")
    print(f"settings window: its eye follows the cursor before the jump: {before}, after it: {after}")
    return [] if before and after else ["the settings window stands still"]


def main() -> int:
    parts = sys.argv[1:] or ["wallpaper", "settings"]
    problems = []
    home = "/tmp/home-clock"
    os.makedirs(home, exist_ok=True)
    plain = dict(os.environ, XDG_SESSION_TYPE="x11", HOME=home)
    faked = dict(plain, LD_PRELOAD=LIB, FAKETIME_TIMESTAMP_FILE=OFFSET, FAKETIME_NO_CACHE="1",
                 DONT_FAKE_MONOTONIC="1")
    procs = [subprocess.Popen(["Xvfb", ":99", "-screen", "0", "1280x720x24", "-nolisten", "tcp"],
                              stderr=subprocess.DEVNULL)]
    time.sleep(1.0)
    procs.append(subprocess.Popen(["openbox"], env=plain, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL))
    time.sleep(1.0)
    try:
        # the probe: does libfaketime move this process's wall clock and leave the monotonic one?
        set_offset("-3600")
        probe = sh(sys.executable, "-c", "import time; print(time.time(), time.monotonic())",
                   env=faked).split()
        real_wall, real_mono = time.time(), time.monotonic()
        wall_gap, mono_gap = real_wall - float(probe[0]), real_mono - float(probe[1])
        print(f"probe: faked wall clock {wall_gap:+.0f} s behind, monotonic {mono_gap:+.1f} s")
        if not (3590 < wall_gap < 3610 and abs(mono_gap) < 5):
            print("PROBLEM: libfaketime does not fake the wall clock as expected; nothing checked")
            return 2

        if "wallpaper" in parts:
            problems += wallpaper(plain, faked, procs)
        if "settings" in parts:
            problems += settings_window(faked, procs)
    finally:
        for p in reversed(procs):
            p.terminate()
        for p in procs:
            try:
                p.wait(timeout=5)
            except subprocess.TimeoutExpired:
                p.kill()
    for p in problems:
        print(f"PROBLEM: {p}")
    print("ok" if not problems else "FAILED")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
