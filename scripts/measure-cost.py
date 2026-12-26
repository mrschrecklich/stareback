#!/usr/bin/env python3
"""Measure what the background costs the whole desktop, not only its own process.

Usage: python3 scripts/measure-cost.py [--seconds 20] [--warmup 3] -- <command that starts it>

First samples Xorg and gnome-shell for `--seconds` with the background off (the baseline), then
starts the command, waits `--warmup` seconds, and samples the same processes plus the command's
own process for `--seconds` again. Prints CPU as % of one core, read from utime+stime in
/proc/<pid>/stat. The command is stopped with SIGTERM at the end. Linux only; standard library.
"""
from __future__ import annotations

import argparse
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

TICK = os.sysconf("SC_CLK_TCK")
DESKTOP = ("Xorg", "gnome-shell")


def pid_of(name: str) -> int | None:
    for entry in os.listdir("/proc"):
        if entry.isdigit():
            try:
                with open(f"/proc/{entry}/comm") as f:
                    if f.read().strip() == name:
                        return int(entry)
            except OSError:
                continue
    return None


def cpu_ticks(pid: int) -> int:
    with open(f"/proc/{pid}/stat") as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])           # utime + stime


def sample(pids: dict[str, int], seconds: float) -> dict[str, float]:
    start = {n: cpu_ticks(p) for n, p in pids.items()}
    t0 = time.monotonic()
    time.sleep(seconds)
    dt = time.monotonic() - t0
    return {n: 100.0 * (cpu_ticks(p) - start[n]) / TICK / dt for n, p in pids.items()}


def show(label: str, res: dict[str, float]) -> None:
    parts = "  ".join(f"{n} {v:5.1f}%" for n, v in res.items())
    print(f"{label:<10} {parts}  total {sum(res.values()):5.1f}% of one core")


def main() -> int:
    p = argparse.ArgumentParser()
    p.add_argument("--seconds", type=float, default=20.0)
    p.add_argument("--warmup", type=float, default=3.0)
    p.add_argument("command", nargs=argparse.REMAINDER)
    a = p.parse_args()
    cmd = a.command[1:] if a.command[:1] == ["--"] else a.command
    if not cmd:
        p.error("give the command that starts the background after --")
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))
    from stareback import control
    pidfile = control.default_pidfile()
    try:
        running = int(pidfile.read_text().strip())
        os.kill(running, 0)
    except (OSError, ValueError):
        running = None
    if running:
        print(f"an instance is already running (pid {running}); stop it first "
              "(`stareback --stop`), or the baseline is wrong", file=sys.stderr)
        return 1
    desk = {n: pid for n in DESKTOP if (pid := pid_of(n))}
    print(f"sampling {', '.join(f'{n}={pid}' for n, pid in desk.items())} for {a.seconds:g} s each")
    base = sample(desk, a.seconds)
    show("off", base)
    proc = subprocess.Popen(cmd)
    try:
        time.sleep(a.warmup)
        if proc.poll() is not None:
            print("the command exited during warm-up", file=sys.stderr)
            return 1
        on = sample({**desk, "program": proc.pid}, a.seconds)
        show("on", on)
        extra = sum(on.values()) - sum(base.values())
        print(f"{'added':<10} {extra:5.1f}% of one core (on minus off)")
    finally:
        proc.send_signal(signal.SIGTERM)
        proc.wait(timeout=10)
    return 0


if __name__ == "__main__":
    sys.exit(main())
