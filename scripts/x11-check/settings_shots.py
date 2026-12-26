#!/usr/bin/env python3
"""Run inside the stareback-x11 container: screenshots of the settings window on a virtual screen,
driven by key presses (xdotool), into /out/settings-*.png. Never touches the real desktop."""
from __future__ import annotations

import os
import subprocess
import sys
import time

ENV = dict(os.environ, DISPLAY=":99", XDG_SESSION_TYPE="x11", HOME="/tmp/home",
           PYTHONPATH="/w/src")


def run(*cmd):
    subprocess.run(cmd, env=ENV, capture_output=True)


def shot(name: str) -> None:
    wid = subprocess.run(["xdotool", "search", "--name", "stareback settings"], env=ENV,
                         capture_output=True, text=True).stdout.split()
    run("import", "-window", wid[0] if wid else "root", f"/out/settings-{name}.png")


def keys(*names: str, gap: float = 0.15) -> None:
    for k in names:
        run("xdotool", "key", k)
        time.sleep(gap)


def main() -> int:
    os.makedirs(ENV["HOME"], exist_ok=True)
    procs = [subprocess.Popen(["Xvfb", ":99", "-screen", "0", "1920x1080x24", "-nolisten", "tcp"],
                              stderr=subprocess.DEVNULL)]
    time.sleep(1)
    procs.append(subprocess.Popen(["openbox"], env=ENV, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL))
    time.sleep(1)
    procs.append(subprocess.Popen([sys.executable, "-m", "stareback.settings_tk"], env=ENV))
    try:
        time.sleep(4)                                     # the intro sweep and fastfetch
        run("xdotool", "mousemove", "300", "60")          # the cursor over the miniature
        time.sleep(1.5)
        shot("1-start")
        keys("Down", "Down", "Down")                      # to Views
        keys("Right", "space")                            # hardware off
        keys("Down", "Right", "Right")                    # 60 s -> 120 s
        time.sleep(0.08)
        shot("2-mid-scramble")
        time.sleep(1.0)
        shot("3-changed")
        keys("Down", "Down", "Down", "Down", "Return")    # Background colour: type it
        time.sleep(0.5)
        shot("4-typing")
        keys("Escape", "F2")
        time.sleep(1.5)
        shot("5-weirdness")
        keys("Right", "Right", "Right")
        time.sleep(1.0)
        keys("Left")
        time.sleep(1.0)
        shot("6-turned-down")
        keys(*["Down"] * 10)                               # to "Try a scene"
        time.sleep(1.0)
        shot("7-scene")
        keys("F2", "Return")                              # Advanced: the program's path
        run("xdotool", "type", "/usr/local/bin/fastfetch")
        time.sleep(0.5)
        shot("8-advanced")
        return 0
    finally:
        for p in reversed(procs):
            p.terminate()


if __name__ == "__main__":
    sys.exit(main())
