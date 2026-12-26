"""Finds and stops a running wallpaper by the pidfile it writes."""
from __future__ import annotations

import os
import signal
import time
from pathlib import Path


def default_pidfile() -> Path:
    base = os.environ.get("XDG_RUNTIME_DIR") or f"/tmp/stareback-{os.getuid()}"
    return Path(base) / "stareback.pid"


def is_stareback(pid: int, proc: Path = Path("/proc")) -> bool:
    """Whether `pid` is the background (`stareback`, up to 0.2.0 `python3 .../stareback`; not
    the settings window), so a pidfile left behind never makes us signal an unrelated process that
    reused the number."""
    try:
        argv = (proc / str(pid) / "cmdline").read_bytes().split(b"\0")
    except OSError:
        return False
    return any(os.path.basename(arg) == b"stareback" for arg in argv[:3])


def running_pid(path: Path, proc: Path = Path("/proc")) -> int | None:
    """The pid of the running instance the pidfile names, or None (stale pidfiles are removed)."""
    try:
        pid = int(path.read_text().strip())
    except (OSError, ValueError):
        return None
    if is_stareback(pid, proc):
        return pid
    path.unlink(missing_ok=True)
    return None


STOP_GRACE = 2.0        # seconds a stopping instance gets before `force` kills it


def stop_running(path: Path, wait: float = 0.0, proc: Path = Path("/proc"),
                 force: bool = False) -> bool:
    """Send SIGTERM to the running instance; with `wait`, wait up to that many seconds for it
    to exit. With `force`, an instance still running after `wait` gets SIGKILL, and up to one
    more second to go: a hung instance ignores SIGTERM and would keep the one-instance lock
    (seen on 2026-12-11). False if none is running."""
    pid = running_pid(path, proc)
    if pid is None:
        return False
    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    path.unlink(missing_ok=True)
    if not _wait_gone(pid, wait, proc) and force:
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        _wait_gone(pid, 1.0, proc)
    return True


def _wait_gone(pid: int, wait: float, proc: Path) -> bool:
    """Wait up to `wait` seconds for `pid` to stop being stareback; True once it has."""
    deadline = time.monotonic() + wait
    while is_stareback(pid, proc):
        if time.monotonic() >= deadline:
            return False
        time.sleep(0.05)
    return True
