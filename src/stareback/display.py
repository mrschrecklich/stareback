"""Monitors, the session type and fitting the text to a monitor; no Tk here.

A window can sit at desktop level only on X11: a Wayland client cannot place itself there, so on
Wayland the program says so and stops instead of opening a normal window.
"""
from __future__ import annotations

import re
import subprocess
from dataclasses import dataclass
from typing import Callable, Mapping

MONITOR_RE = re.compile(
    r"^\s*\d+:\s+\+?(\*?)(\S+)\s+(\d+)/\d+x(\d+)/\d+([+-]\d+)([+-]\d+)(?:\s.*)?$")

# the share of the monitor the content may fill when the font size is automatic: it gives the
# 15 pt on a 3440x1440 ultrawide. Where that would make cells
# smaller than MIN_CELL, the share grows just enough for cells of that size, up to FILL_MAX, so
# the size changes smoothly with the monitor (no jump at some width)
FILL_WIDTH, FILL_HEIGHT = 0.45, 0.4
FILL_MAX_WIDTH, FILL_MAX_HEIGHT = 0.95, 0.9
MIN_CELL = (8, 16)                  # pixels: DejaVu Sans Mono at 12 pt, still easy to read


@dataclass(frozen=True)
class Monitor:
    name: str
    width: int
    height: int
    x: int
    y: int
    primary: bool = False


def parse_monitors(text: str) -> list[Monitor]:
    """Parse `xrandr --listmonitors`; a `*` before the name marks the primary monitor.
    The outputs it is on come last; one that spans several has a name of its own, which the
    wallpaper goes by."""
    out = []
    for line in text.splitlines():
        m = MONITOR_RE.match(line)
        if m:
            star, name, w, h, x, y = m.groups()
            out.append(Monitor(name, int(w), int(h), int(x), int(y), primary=star == "*"))
    return out


def list_monitors() -> list[Monitor]:
    text = subprocess.run(["xrandr", "--listmonitors"], capture_output=True, text=True,
                          check=True, timeout=10).stdout
    return parse_monitors(text)


def session_problem(env: Mapping[str, str]) -> str | None:
    """Why the background cannot run in this session, or None if it can."""
    if env.get("XDG_SESSION_TYPE", "").lower() == "wayland":
        return ("this is a Wayland session; stareback needs X11, because a Wayland program "
                "cannot place a window at desktop level. Choose an X11 session at login "
                "(for GNOME: \"Ubuntu on Xorg\" or \"GNOME on Xorg\").")
    if not env.get("DISPLAY"):
        return "no X display (DISPLAY is not set); start it from a desktop session."
    return None


def fit_font_size(cols: int, rows: int, width: int, height: int,
                  measure: Callable[[int], tuple[int, int]], low: int = 6, high: int = 48) -> int:
    """The font size from `low` to `high` with the biggest cell at which `cols` x `rows` cells
    fit in a share of `width` x `height` pixels (on a tie the smaller size). The share is
    FILL_WIDTH x FILL_HEIGHT, grown where needed so MIN_CELL fits, but never past FILL_MAX.
    `measure(size)` gives a cell's (width, height) in pixels, which need not grow with the size
    (hinting makes 13 pt wider than 15 pt in DejaVu Sans Mono). `low` if nothing fits."""
    # budgets in pixels, not shares: a share times the width can round just below cols * 8
    # and refuse the 8x16 cell it was grown for
    bw = min(width * FILL_MAX_WIDTH, max(width * FILL_WIDTH, cols * MIN_CELL[0]))
    bh = min(height * FILL_MAX_HEIGHT, max(height * FILL_HEIGHT, rows * MIN_CELL[1]))
    fits = [(cw * ch, -size) for size in range(low, high + 1)
            for cw, ch in [measure(size)] if cols * cw <= bw and rows * ch <= bh]
    return -max(fits)[1] if fits else low
