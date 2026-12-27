"""Calls things later on Tk's thread, timed by the monotonic clock.

Tk 8.6 times its own `after` by the wall clock: when that is set back an hour, as network time
does after a boot with the clock chip ahead, everything waiting there waits an hour longer. Here a
thread sleeps until the next call is due and rings through a pipe, which Tk watches like any
other input. The thread waits in `select`: the timeouts of Python's locks go by the wall clock
too before 3.11.
"""
from __future__ import annotations

import heapq
import os
import select
import sys
import threading
import time
import tkinter as tk
from collections import deque
from typing import Callable


class Timers:
    def __init__(self, root: tk.Tk):
        self.root = root
        self.lock = threading.Lock()
        self.waiting: list[tuple[float, int, Callable[[], object]]] = []    # a heap: (due, number, call)
        self.due: deque[Callable[[], object]] = deque()
        self.number = 0                 # calls due at the same time come in the order they were given
        self.closed = False
        self.bell, self.ring = os.pipe()        # the thread rings, Tk listens
        self.news, self.tell = os.pipe()        # something is due earlier than the thread knows, or the end
        for fd in (self.bell, self.ring, self.tell):
            os.set_blocking(fd, False)          # a full pipe rings all the same
        root.tk.createfilehandler(self.bell, tk.READABLE, self.run_due)
        self.thread = threading.Thread(target=self.wait, daemon=True)
        self.thread.start()

    def later(self, seconds: float, call: Callable[[], object]) -> None:
        """`call()` on Tk's thread in so many seconds; may be asked from any thread."""
        with self.lock:
            if self.closed:
                return
            self.number += 1
            heapq.heappush(self.waiting, (time.monotonic() + seconds, self.number, call))
            if self.waiting[0][1] == self.number:
                self.poke(self.tell)

    @staticmethod
    def poke(fd: int) -> None:
        try:
            os.write(fd, b"x")
        except BlockingIOError:
            pass

    def wait(self) -> None:
        while True:
            with self.lock:
                if self.closed:
                    break
                now = time.monotonic()
                while self.waiting and self.waiting[0][0] <= now:
                    self.due.append(heapq.heappop(self.waiting)[2])
                if self.due:
                    self.poke(self.ring)
                left = max(0.0, self.waiting[0][0] - now) if self.waiting else None
            if select.select([self.news], [], [], left)[0]:
                os.read(self.news, 4096)
        for fd in (self.ring, self.news, self.tell):
            os.close(fd)

    def run_due(self, *_) -> None:
        try:
            os.read(self.bell, 4096)
        except BlockingIOError:
            pass
        for _ in range(len(self.due)):          # what these ask for comes the next time
            if self.closed:
                return
            try:
                self.due.popleft()()
            except Exception:                   # as Tk does with its own: said, and the window goes on
                self.root.report_callback_exception(*sys.exc_info())

    def close(self) -> None:
        """Nothing is called any more. On Tk's thread, before the window is gone."""
        with self.lock:
            if self.closed:
                return
            self.closed = True
            self.poke(self.tell)
        self.root.tk.deletefilehandler(self.bell)
        os.close(self.bell)
