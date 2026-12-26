"""Live system figures read from /proc, plus the text widgets that show them.

Parsers take the file's text, so tests feed literal strings; `LiveStats.sample` is the only
part that touches the filesystem.
"""
from __future__ import annotations

from collections import deque
from dataclasses import dataclass
from pathlib import Path

SPARK = "▁▂▃▄▅▆▇█"


def parse_proc_stat(text: str) -> tuple[int, int]:
    """Return (idle, total) jiffies of the aggregate `cpu` line of /proc/stat."""
    for line in text.splitlines():
        if line.startswith("cpu "):
            nums = [int(n) for n in line.split()[1:]]
            idle = nums[3] + (nums[4] if len(nums) > 4 else 0)  # idle + iowait
            # guest and guest_nice are already counted in user and nice
            total = sum(nums[:8])
            return idle, total
    raise ValueError("no aggregate cpu line in /proc/stat")


def cpu_percent(prev: tuple[int, int], cur: tuple[int, int]) -> float:
    """Busy share between two /proc/stat samples, in percent."""
    d_idle = cur[0] - prev[0]
    d_total = cur[1] - prev[1]
    if d_total <= 0:
        return 0.0
    return max(0.0, min(100.0, 100.0 * (d_total - d_idle) / d_total))


def parse_meminfo(text: str) -> tuple[int, int]:
    """Return (used, total) in KiB, with used = MemTotal - MemAvailable (as fastfetch does)."""
    vals: dict[str, int] = {}
    for line in text.splitlines():
        key, _, rest = line.partition(":")
        if key in ("MemTotal", "MemAvailable"):
            vals[key] = int(rest.split()[0])
    total = vals["MemTotal"]
    return total - vals.get("MemAvailable", 0), total


def parse_uptime(text: str) -> float:
    return float(text.split()[0])


def parse_loadavg(text: str) -> tuple[float, float, float]:
    a, b, c = text.split()[:3]
    return float(a), float(b), float(c)


def format_uptime(seconds: float) -> str:
    """fastfetch's style: '3 days, 4 hours, 5 mins'; zero parts are left out."""
    s = int(seconds)
    days, s = divmod(s, 86400)
    hours, s = divmod(s, 3600)
    mins = s // 60
    parts = []
    if days:
        parts.append(f"{days} day{'s' if days != 1 else ''}")
    if hours:
        parts.append(f"{hours} hour{'s' if hours != 1 else ''}")
    if mins or not parts:
        parts.append(f"{mins} min{'s' if mins != 1 else ''}")
    return ", ".join(parts)


def format_gib(kib: int) -> str:
    return f"{kib / 1048576:.2f} GiB"


def bar(fraction: float, width: int) -> str:
    """A filled/empty block bar of exactly `width` cells."""
    fraction = max(0.0, min(1.0, fraction))
    filled = round(fraction * width)
    return "█" * filled + "░" * (width - filled)


def sparkline(values: list[float], width: int, top: float = 100.0) -> str:
    """The last `width` values as block characters, scaled 0..top; right-padded with spaces,
    so a short history starts next to whatever precedes it."""
    tail = list(values)[-width:]
    chars = []
    for v in tail:
        level = max(0.0, min(1.0, v / top if top else 0.0))
        chars.append(SPARK[min(len(SPARK) - 1, int(level * len(SPARK)))])
    return "".join(chars) + " " * (width - len(chars))


@dataclass
class Snapshot:
    cpu: float
    mem_used_kib: int
    mem_total_kib: int
    uptime_s: float
    load: tuple[float, float, float]


class LiveStats:
    """Samples /proc on demand and keeps a short history for sparklines."""

    def __init__(self, history: int = 60, proc: Path = Path("/proc")):
        self.proc = proc
        self.cpu_hist: deque[float] = deque(maxlen=history)
        self.mem_hist: deque[float] = deque(maxlen=history)
        self._prev_stat: tuple[int, int] | None = None
        self.last: Snapshot | None = None

    def _read(self, name: str) -> str:
        return (self.proc / name).read_text()

    def sample(self) -> Snapshot:
        stat = parse_proc_stat(self._read("stat"))
        cpu = cpu_percent(self._prev_stat, stat) if self._prev_stat else 0.0
        self._prev_stat = stat
        used, total = parse_meminfo(self._read("meminfo"))
        snap = Snapshot(cpu, used, total, parse_uptime(self._read("uptime")),
                        parse_loadavg(self._read("loadavg")))
        self.cpu_hist.append(cpu)
        self.mem_hist.append(100.0 * used / total if total else 0.0)
        self.last = snap
        return snap
