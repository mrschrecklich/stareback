"""Calls on Tk's thread by the monotonic clock; needs an X display (skipped without one). That a wall
clock set back does not hold them up is checked in scripts/x11-check/clock_jump.py."""
import os
import threading
import time

import pytest

tk = pytest.importorskip("tkinter")
from stareback.timers import Timers  # noqa: E402

pytestmark = pytest.mark.skipif(not os.environ.get("DISPLAY"), reason="needs an X display")


@pytest.fixture
def timers():
    root = tk.Tk()
    root.withdraw()
    t = Timers(root)
    yield t
    t.close()
    root.destroy()


def until(timers, done, seconds=3.0):
    end = time.monotonic() + seconds
    while not done() and time.monotonic() < end:
        timers.root.update()
        time.sleep(0.002)
    return done()


def test_calls_come_in_order_when_they_are_due_and_not_before(timers):
    got, t0 = [], time.monotonic()
    for name, seconds in [("late", 0.15), ("a", 0.05), ("b", 0.05), ("now", 0)]:
        timers.later(seconds, lambda name=name: got.append((name, time.monotonic() - t0)))
    assert until(timers, lambda: len(got) == 4)
    assert [g[0] for g in got] == ["now", "a", "b", "late"]
    assert all(at >= due for (_, at), due in zip(got, (0, 0.05, 0.05, 0.15)))


def test_another_thread_may_ask_and_the_call_comes_on_tk_s(timers):
    got = []
    threading.Thread(target=lambda: timers.later(0, lambda: got.append(threading.current_thread()))).start()
    assert until(timers, lambda: got) and got == [threading.main_thread()]


def test_a_call_that_asks_again_lets_the_window_live_and_one_that_fails_is_reported(timers, monkeypatch):
    said, count = [], []
    monkeypatch.setattr(timers.root, "report_callback_exception", lambda kind, *_: said.append(kind), raising=False)

    def again():
        count.append(1)
        timers.later(0, again)
    again()
    timers.later(0, lambda: 1 / 0)
    timers.root.update()                # returns, though there is always something due
    assert until(timers, lambda: said and len(count) > 5) and said == [ZeroDivisionError]


def test_after_the_end_nothing_is_called(timers):
    got = []
    timers.later(0.02, lambda: got.append(1))
    timers.close()
    timers.later(0, lambda: got.append(2))
    timers.close()                      # twice is once
    timers.thread.join(2)
    assert not timers.thread.is_alive() and not until(timers, lambda: got, 0.1)
