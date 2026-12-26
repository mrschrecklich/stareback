import signal
import subprocess
import sys
import time
from pathlib import Path

from stareback import control


def fake_instance(tmp_path, name="stareback", body="import time\ntime.sleep(30)\n"):
    """A process run as `python3 <dir>/stareback`, as the installed command runs. Returned
    once its /proc cmdline shows that name: right after Popen it is still empty most times
    (measured: 389 of 400), which made the tests that look it up flaky."""
    script = tmp_path / name
    script.write_text(body)
    child = subprocess.Popen([sys.executable, str(script)])
    deadline = time.monotonic() + 5.0
    cmdline = Path(f"/proc/{child.pid}/cmdline")
    while name.encode() not in cmdline.read_bytes() and time.monotonic() < deadline:
        time.sleep(0.005)
    return child


def test_pidfile_written_and_stop_signals_that_process(tmp_path):
    pidfile = tmp_path / "stareback.pid"
    child = fake_instance(tmp_path)
    try:
        pidfile.write_text(f"{child.pid}\n")
        assert pidfile.read_text().strip() == str(child.pid)
        assert control.running_pid(pidfile) == child.pid
        assert control.stop_running(pidfile, wait=3.0) is True
        assert child.wait(timeout=3) == -signal.SIGTERM
        assert not pidfile.exists()
    finally:
        if child.poll() is None:
            child.kill()


DEAF = ("import signal, time\nsignal.signal(signal.SIGTERM, signal.SIG_IGN)\n"
        "open(__file__ + '.deaf', 'w').close()\ntime.sleep(30)\n")


def deaf_instance(tmp_path):
    """A fake instance that ignores SIGTERM, returned once its handler is in place."""
    child = fake_instance(tmp_path, body=DEAF)
    ready, deadline = tmp_path / "stareback.deaf", time.monotonic() + 5.0
    while not ready.exists() and time.monotonic() < deadline:
        time.sleep(0.005)
    return child


def test_force_kills_an_instance_that_ignores_sigterm(tmp_path):
    # seen on 2026-12-11: a background frozen by a clock jump never ran its SIGTERM handler,
    # kept the one-instance lock, and so Stop and Start both did nothing
    pidfile = tmp_path / "stareback.pid"
    child = deaf_instance(tmp_path)
    try:
        pidfile.write_text(f"{child.pid}\n")
        assert control.stop_running(pidfile, wait=0.3, force=True) is True
        assert child.wait(timeout=3) == -signal.SIGKILL
    finally:
        if child.poll() is None:
            child.kill()


def test_without_force_an_instance_that_ignores_sigterm_is_left_running(tmp_path):
    pidfile = tmp_path / "stareback.pid"
    child = deaf_instance(tmp_path)
    try:
        pidfile.write_text(f"{child.pid}\n")
        assert control.stop_running(pidfile, wait=0.3) is True
        assert child.poll() is None
    finally:
        child.kill()


def test_a_pidfile_naming_an_unrelated_process_never_signals_it(tmp_path):
    # a reused pid made --stop SIGTERM whatever process now had that number
    pidfile = tmp_path / "stareback.pid"
    other = subprocess.Popen(["sleep", "30"])
    try:
        pidfile.write_text(f"{other.pid}\n")
        assert control.running_pid(pidfile) is None
        assert not pidfile.exists()                     # stale: removed
        pidfile.write_text(f"{other.pid}\n")
        assert control.stop_running(pidfile) is False
        time.sleep(0.2)
        assert other.poll() is None                     # still alive
    finally:
        other.kill()


def test_stop_without_a_running_instance(tmp_path):
    assert control.stop_running(tmp_path / "none.pid") is False
    stale = tmp_path / "stale.pid"
    stale.write_text("999999999\n")                     # no such process
    assert control.stop_running(stale) is False
    assert not stale.exists()


def test_only_the_background_counts_as_a_running_instance(tmp_path):
    # the settings window's command line also contains "stareback"
    proc = tmp_path / "proc"
    for pid, argv in {1: ["/usr/bin/python3", "/usr/bin/stareback", "--replace"],
                      3: ["/usr/bin/python3", "/usr/bin/stareback-settings"],
                      4: ["vim", "notes-about-stareback.txt"],
                      5: ["/home/u/.local/bin/stareback"]}.items():
        (proc / str(pid)).mkdir(parents=True)
        (proc / str(pid) / "cmdline").write_bytes(b"\0".join(a.encode() for a in argv) + b"\0")
    assert [p for p in range(1, 7) if control.is_stareback(p, proc)] == [1, 5]
