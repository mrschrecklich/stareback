#!/usr/bin/env python3
"""Run inside the stareback-x11 container with the wallpaper as /usr/bin/stareback: "Try a scene" in the
real settings window with the real program. Play, another one, Stop, and closing the window while a
scene plays; the background must be as it was each time. Exits 1 if not."""
from __future__ import annotations

import os
import subprocess
import sys
import time
from pathlib import Path

ENV = dict(os.environ, DISPLAY=":99", XDG_SESSION_TYPE="x11", HOME="/tmp/home", XDG_RUNTIME_DIR="/tmp/run",
           PYTHONPATH="/w/src")
bad = 0


def keys(*names: str, gap: float = 0.1) -> None:
    for k in names:
        subprocess.run(["xdotool", "key", k], env=ENV)
        time.sleep(gap)


def background() -> str | None:
    """The options of the running background, or None."""
    try:
        pid = Path("/tmp/run/stareback.pid").read_text().strip()
        return " ".join(Path(f"/proc/{pid}/cmdline").read_text().split("\0")[1:]).strip()
    except OSError:
        return None


def expect(what: str, fits) -> None:
    global bad
    end = time.monotonic() + 6
    while time.monotonic() < end and not fits(background()):
        time.sleep(0.05)
    time.sleep(1.0)                     # and it stays so
    got = background()
    bad += not fits(got)
    print(f"{'ok  ' if fits(got) else 'FAIL'} {what}: {got!r}", flush=True)


def window() -> subprocess.Popen:
    p = subprocess.Popen([sys.executable, "-m", "stareback.settings_tk"], env=ENV)
    time.sleep(2.5)
    code = "from stareback.settings_model import FOCUSABLE, ROWS; p = [ROWS[i].name for i in FOCUSABLE if ROWS[i].page == 1]; print(p.index('scene'))"
    rows = int(subprocess.run([sys.executable, "-c", code], env=ENV, capture_output=True, text=True, check=True).stdout)
    keys("F2", *["Down"] * rows)        # to "Try a scene"
    return p


def main() -> int:
    for d in (ENV["HOME"], ENV["XDG_RUNTIME_DIR"]):
        os.makedirs(d, exist_ok=True)
    procs = [subprocess.Popen(["Xvfb", ":99", "-screen", "0", "1920x1080x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL)]
    time.sleep(1)
    procs.append(subprocess.Popen(["openbox"], env=ENV, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
    time.sleep(0.5)
    settings = Path(ENV["HOME"]) / ".config/stareback/config.ini"
    playing = lambda name: lambda got: got is not None and got.endswith(f"--scene {name}")  # noqa: E731
    try:
        procs.append(window())
        keys("Return")
        subprocess.run(["xdotool", "type", "dvd"], env=ENV)
        keys("Return", "space")
        expect("played with the background off", playing("dvd"))
        keys("space")
        expect("stopped: off again", lambda got: got is None)
        subprocess.Popen(["stareback"], env=ENV, stderr=subprocess.DEVNULL)
        expect("the background runs", lambda got: got == "")
        time.sleep(2.2)                 # the window looks every 2 s
        keys("space")
        expect("played over it", playing("dvd"))
        keys("Right", "space")
        expect("another one", playing("eye-leak"))
        keys("space")
        expect("stopped: it goes on as set", lambda got: got == "--replace")
        keys("space")
        expect("played again", playing("eye-leak"))
        keys("Escape")
        expect("the window closed: it goes on as set", lambda got: got == "--replace")
        subprocess.run(["stareback", "--stop"], env=ENV)
        procs.append(window())
        for gap in (0.0, 0.2, 0.5):     # quicker than what runs is looked at
            for _ in range(4):
                keys("space", gap=gap)
            expect(f"play, stop, play, stop, {gap} s between: off as before", lambda got: got is None)
        bad_file = settings.exists()
        print(f"{'FAIL' if bad_file else 'ok  '} the settings file was left alone")
        subprocess.run(["stareback", "--stop"], env=ENV)
        return 1 if bad or bad_file else 0
    finally:
        for p in reversed(procs):
            p.terminate()


if __name__ == "__main__":
    sys.exit(main())
