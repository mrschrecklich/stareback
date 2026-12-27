"""What fastfetch shows: the title, the `Key: Value` lines, and the coloured distro logo.

fastfetch is run as a subprocess; its text output is parsed, so the wording is exactly
fastfetch's own. Without fastfetch a small /etc/os-release + /proc fallback is used.
"""
from __future__ import annotations

import os
import platform
import re
import shlex
import shutil
import signal
import socket
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path

ANSI_RE = re.compile(r"\x1b\[([0-9;]*)m")

# xterm's default palette; bold switches 30-37 to the bright row, as terminals do.
BASE = ["#2e3436", "#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a", "#d3d7cf"]
BRIGHT = ["#555753", "#ef2929", "#8ae234", "#fce94f", "#729fcf", "#ad7fa8", "#34e2e2", "#eeeeec"]
DEFAULT_FG = "#d0d0d0"

Segment = tuple[str, str]          # (text, "#rrggbb")
LogoRow = list[Segment]


@dataclass
class Info:
    title: str
    lines: list[tuple[str, str]]   # (key, value) in fastfetch's order
    logo: list[LogoRow] = field(default_factory=list)
    accent: str = BRIGHT[6]        # the logo's main colour, used for keys like fastfetch does
    source: str = "fastfetch"


def xterm256(n: int) -> str:
    if n < 8:
        return BASE[n]
    if n < 16:
        return BRIGHT[n - 8]
    if n < 232:
        n -= 16
        steps = [0, 95, 135, 175, 215, 255]
        r, g, b = steps[n // 36], steps[(n // 6) % 6], steps[n % 6]
        return f"#{r:02x}{g:02x}{b:02x}"
    v = 8 + 10 * (n - 232)
    return f"#{v:02x}{v:02x}{v:02x}"


def parse_ansi(text: str) -> list[LogoRow]:
    """Split ANSI-coloured text into rows of (text, colour) segments.

    Colour state carries across lines, as in a terminal. Adjacent segments of one colour are
    merged; trailing blank rows are dropped.
    """
    rows: list[LogoRow] = []
    fg_index: int | None = None    # 0-7 for the basic colours, so bold can brighten them
    fg_hex: str | None = None      # 256-colour or truecolor
    bold = False

    def colour() -> str:
        if fg_hex:
            return fg_hex
        if fg_index is None:
            return DEFAULT_FG
        return (BRIGHT if bold else BASE)[fg_index]

    for raw in text.split("\n"):
        row: LogoRow = []
        pos = 0
        for m in ANSI_RE.finditer(raw):
            if m.start() > pos:
                _append(row, raw[pos:m.start()], colour())
            pos = m.end()
            codes = [int(c) if c else 0 for c in m.group(1).split(";")] if m.group(1) else [0]
            i = 0
            while i < len(codes):
                c = codes[i]
                if c == 0:
                    fg_index, fg_hex, bold = None, None, False
                elif c == 1:
                    bold = True
                elif c == 22:
                    bold = False
                elif 30 <= c <= 37:
                    fg_index, fg_hex = c - 30, None
                elif 90 <= c <= 97:
                    fg_index, fg_hex = None, BRIGHT[c - 90]
                elif c == 39:
                    fg_index, fg_hex = None, None
                elif c == 38 and i + 2 < len(codes) and codes[i + 1] == 5:
                    fg_index, fg_hex = None, xterm256(codes[i + 2])
                    i += 2
                elif c == 38 and i + 4 < len(codes) and codes[i + 1] == 2:
                    r, g, b = codes[i + 2:i + 5]
                    fg_index, fg_hex = None, f"#{r:02x}{g:02x}{b:02x}"
                    i += 4
                i += 1
        if pos < len(raw):
            _append(row, raw[pos:], colour())
        rows.append(row)
    while rows and not "".join(t for t, _ in rows[-1]).strip():
        rows.pop()
    return rows


def _append(row: LogoRow, text: str, col: str) -> None:
    if not text:
        return
    if row and row[-1][1] == col:
        row[-1] = (row[-1][0] + text, col)
    else:
        row.append((text, col))


def strip_ansi(text: str) -> str:
    return ANSI_RE.sub("", text)


def parse_info(text: str) -> tuple[str, list[tuple[str, str]]]:
    """Parse `fastfetch --logo none --pipe true`: a title, a dashed separator, `Key: Value` lines.

    The colour-block rows at the end (escape codes only) are skipped; the renderer draws its own.
    """
    title = ""
    lines: list[tuple[str, str]] = []
    for raw in text.splitlines():
        line = strip_ansi(raw).rstrip()
        if not line.strip() or set(line.strip()) == {"-"}:
            continue
        key, sep, value = line.partition(": ")
        if sep:
            lines.append((key, value))
        elif not title and not lines:
            title = line
    return title, lines


def dominant_colour(logo: list[LogoRow]) -> str:
    """The colour covering the most non-blank logo characters."""
    count: dict[str, int] = {}
    for row in logo:
        for text, col in row:
            count[col] = count.get(col, 0) + len(text.replace(" ", ""))
    return max(count, key=count.get) if count else BRIGHT[6]


NO_TERMINAL_KEYS = {"Terminal", "Terminal Font"}


def find_fastfetch(explicit: str | None = None) -> str | None:
    if explicit:
        if explicit.startswith("~/"):   # typed in the settings: no shell has put the home folder there
            explicit = os.path.expanduser(explicit)
        return explicit if os.access(explicit, os.X_OK) else None
    return shutil.which("fastfetch")


def shell_command(binary: str, args: list[str], shell: str | None = None) -> list[str]:
    """Run fastfetch from the user's login shell, so its `Shell:` line names that shell and not
    this Python program. The trailing `; true` stops the shell from exec-ing fastfetch in its
    place, which would make Python the parent again."""
    # without $SHELL prefer bash: dash makes fastfetch name the launching program again
    shell = shell or os.environ.get("SHELL") or shutil.which("bash") or "/bin/sh"
    return [shell, "-c", " ".join(shlex.quote(a) for a in [binary, *args]) + "; true"]


def from_fastfetch(binary: str, logo: str | None = None, structure: str | None = None,
                   timeout: float = 10.0) -> Info:
    def run(args: list[str]) -> str:
        # its own process group, so a timeout kills fastfetch too and not just the shell
        proc = subprocess.Popen(shell_command(binary, args), stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True, start_new_session=True)
        try:
            out, err = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.communicate()
            raise
        if proc.returncode != 0 or not out.strip():
            raise subprocess.SubprocessError(err.strip() or "fastfetch printed nothing")
        return out
    info_args = ["--logo", "none", "--pipe", "true"] + (["-s", structure] if structure else [])
    title, lines = parse_info(run(info_args))
    if not structure:   # a wallpaper has no terminal; fastfetch would name whatever launched it
        lines = [(k, v) for k, v in lines if k not in NO_TERMINAL_KEYS]
    logo_args = ["-s", "none", "--pipe", "false"] + (["--logo", logo] if logo else [])
    rows = parse_ansi(run(logo_args))
    return Info(title, lines, rows, dominant_colour(rows))


def parse_os_release(text: str) -> dict[str, str]:
    out = {}
    for line in text.splitlines():
        k, sep, v = line.partition("=")
        if sep:
            out[k.strip()] = v.strip().strip('"')
    return out


FALLBACK_LOGO = [
    "   .--.   ",
    "  |o_o |  ",
    "  |:_/ |  ",
    " //   \\ \\ ",
    "(|     | )",
    "/'\\_   _/`\\",
    "\\___)=(___/",
]


def fallback() -> Info:
    """Enough to draw something when fastfetch is missing or fails."""
    from . import livestats  # local import: keeps sysinfo importable on its own
    try:
        osr = parse_os_release(Path("/etc/os-release").read_text())
    except OSError:
        osr = {}
    lines = [("OS", f"{osr.get('PRETTY_NAME', platform.system())} {platform.machine()}"),
             ("Kernel", f"{platform.system()} {platform.release()}")]
    try:
        lines.append(("Uptime", livestats.format_uptime(
            livestats.parse_uptime(Path("/proc/uptime").read_text()))))
        used, total = livestats.parse_meminfo(Path("/proc/meminfo").read_text())
        lines.append(("Memory", f"{livestats.format_gib(used)} / {livestats.format_gib(total)}"))
    except (OSError, ValueError, KeyError):
        pass
    title = f"{os.environ.get('USER', 'user')}@{socket.gethostname()}"
    logo = [[(row, BRIGHT[3])] for row in FALLBACK_LOGO]
    return Info(title, lines, logo, BRIGHT[3], source="fallback")


def collect(binary: str | None = None, logo: str | None = None,
            structure: str | None = None) -> Info:
    path = find_fastfetch(binary)
    if path:
        try:
            return from_fastfetch(path, logo, structure)
        except (subprocess.SubprocessError, OSError) as e:
            print(f"stareback: fastfetch failed ({e}); using the built-in fallback",
                  file=sys.stderr)
    elif binary:
        print(f"stareback: {binary} is not an executable; using the built-in fallback",
              file=sys.stderr)
    return fallback()
