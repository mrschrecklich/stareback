"""stareback-settings: the settings window, in the wallpaper's own look.

Monospace text on the background colour, keys in the accent colour, values that scramble into
their new text when they change (the wallpaper's morph engine), and on top a live miniature of
the background on the chosen monitor, whose eye follows the cursor across this window.
"""
from __future__ import annotations

import os
import subprocess
import sys
import threading
import time
import tkinter as tk
import tkinter.font as tkfont
from datetime import datetime
from pathlib import Path

from . import autostart, config, control, display, eye as eyemod, livestats, sysinfo, views
from .morph import Morph
from .settings_model import AUTO, FOCUSABLE, PAGES, ROWS, WIDTH, Model, Segment
from .timers import Timers
from .weird import LEVELS, Scene, forget, parse_scenes

FONT = ("DejaVu Sans Mono", 11)
FG = "#d7dae0"
DIM = "#5c6370"
OK = "#98c379"
WARN = "#e5c07b"
PREVIEW_MAX_H = 260
FRAME = 0.033             # seconds
EYE_FRAME = 0.05

# how much of a cell a glyph inks, for the miniature (0 blank .. 1 solid)
INK = {" ": 0.0, "█": 1.0, "▓": 0.75, "▒": 0.5, "░": 0.3, "▁": 0.15, "▂": 0.25, "▃": 0.4,
       "▄": 0.5, "▅": 0.6, "▆": 0.75, "▇": 0.9}
INK.update({c: 0.15 for c in ".,'`"})
INK.update({c: 0.3 for c in ":-;~_"})
INK.update({c: 0.45 for c in "=+^\""})
INK.update({c: 0.85 for c in "#%&$@■"})


def blend(colour: str, bg: str, amount: float) -> str:
    a = [int(colour[k:k + 2], 16) for k in (1, 3, 5)]
    b = [int(bg[k:k + 2], 16) for k in (1, 3, 5)]
    return "#" + "".join(f"{round(y + (x - y) * amount):02x}" for x, y in zip(a, b))


def run_detached(cmd: list[str]) -> subprocess.Popen:
    return subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                     stderr=subprocess.DEVNULL, start_new_session=True)


def fastfetch_status(path: str = "") -> str:
    binary = sysinfo.find_fastfetch(path or None)
    if not binary:
        return ""
    try:
        out = subprocess.run([binary, "--version"], capture_output=True, text=True,
                             timeout=5).stdout.split()
        version = out[1] if len(out) > 1 else ""
    except (OSError, subprocess.SubprocessError):
        version = ""
    return f"{binary} {version}".strip()


SETTLE = 3.5         # seconds until a start or a stop shows in what `running` finds
NO_PROGRAM = "the background's program, stareback, is not installed"


def why(e: OSError) -> str:
    """What to say when the background could not be started."""
    if isinstance(e, FileNotFoundError) and e.filename == autostart.command()[0]:
        return NO_PROGRAM
    said = e.strerror or str(e) or type(e).__name__
    return f"could not start it: {said}" + (f" ({e.filename})" if e.filename else "")


class Actions:
    """What the window's buttons and toggles do to the system; replaced in tests."""

    def __init__(self, config_path=None):
        self.config_path = config_path
        self.pidfile = control.default_pidfile()
        self.child: subprocess.Popen | None = None     # the background this window started last

    def running(self) -> int | None:
        return control.running_pid(self.pidfile)

    def autostart_enabled(self) -> bool:
        return autostart.enabled()

    def set_autostart(self, on: bool) -> None:
        if on:
            autostart.enable()
        else:
            autostart.disable()

    def save(self, values: dict) -> None:
        config.save(values, self.config_path)

    def forget(self) -> bool:
        """Delete what the weird part remembers; a running background notices and forgets too."""
        return forget()

    def start(self, replace: bool = False) -> None:
        try:
            self.launch(autostart.command() + (["--replace"] if replace else []))
        finally:
            self.try_file().unlink(missing_ok=True)

    def launch(self, cmd: list[str]) -> None:
        """The one started before may not have written its pidfile yet: it is ended by itself, or
        the two would race for the place."""
        self.end_child()
        self.child = run_detached(cmd)

    def end_child(self) -> None:
        if self.child is not None and self.child.poll() is None:
            self.child.terminate()

    def try_file(self) -> Path:
        return self.pidfile.with_name("stareback-try.ini")

    def scenes(self) -> list[Scene]:
        """What the program can play; it is asked, so there is no second list here."""
        out = subprocess.run(autostart.command() + ["--list-scenes"], stdin=subprocess.DEVNULL,
                             capture_output=True, text=True, timeout=10)
        return parse_scenes(out.stdout) if out.returncode == 0 else []

    def play(self, values: dict, scene: str) -> None:
        """One scene with the settings as the window shows them, saved or not. They go into a file
        of their own: the settings file stays as it is."""
        path = self.try_file()
        config.save(values, path, mode=0o600)
        try:
            self.launch(autostart.command() + ["--replace", "--config", str(path), "--scene", scene])
        except OSError:
            path.unlink(missing_ok=True)
            raise

    def stop(self) -> None:
        self.end_child()
        self.try_file().unlink(missing_ok=True)
        # a hung instance ignores SIGTERM and would keep the lock: SIGKILL after the grace
        control.stop_running(self.pidfile, wait=control.STOP_GRACE, force=True)


class SettingsWindow:
    def __init__(self, actions: Actions | None = None, values: dict | None = None,
                 monitors: list | None = None, info: sysinfo.Info | None = None):
        self.actions = actions or Actions()
        warnings: list[str] = []
        if values is None:
            values, warnings = config.load(getattr(self.actions, "config_path", None))
        try:
            monitors = display.list_monitors() if monitors is None else monitors
        except (OSError, subprocess.SubprocessError):
            monitors = []
        self.model = Model(values, monitors=monitors)
        if warnings:                   # e.g. a line in the file it could not read
            more = f" (+{len(warnings) - 1} more)" if len(warnings) > 1 else ""
            self.model.message = warnings[0].split(": ", 1)[-1] + more
        self.refused = False           # the eye has objected to being turned down
        self.closing = False           # asked to close once with unsaved changes: say so first
        self.problem = ""              # why the background did not start
        self.stopper: threading.Thread | None = None
        self.before_try: bool | None = None    # while a scene plays: whether the background ran before
        # whether the background is on, a tried scene aside: what this window did last, and once that
        # has had the time to happen, what is found
        self.on, self.settled = False, 0.0
        self.root = tk.Tk(className="stareback-settings")
        self.root.title("stareback settings")
        self.root.resizable(False, False)
        self.timers = Timers(self.root)
        self.later = self.timers.later
        self.root.bind("<Destroy>", lambda e: self.timers.close() if e.widget is self.root else None)
        self.font = tkfont.Font(family=FONT[0], size=FONT[1])
        self.bold = tkfont.Font(family=FONT[0], size=FONT[1], weight="bold")
        self.cw, self.ch = self.font.measure("M"), self.font.metrics("linespace")
        self.info = info or sysinfo.fallback()
        self.accent = self.info.accent
        bg = values["bg"]
        self.root.configure(bg=bg)

        self.preview = tk.Canvas(self.root, width=WIDTH * self.cw, height=PREVIEW_MAX_H,
                                 bg=bg, highlightthickness=0, borderwidth=0)
        self.preview.pack(padx=0, pady=(self.ch // 2, 0))
        self.image = tk.PhotoImage(width=WIDTH * self.cw, height=PREVIEW_MAX_H)
        self.preview_item = self.preview.create_image(0, 0, anchor="nw", image=self.image)
        self.preview_label = self.preview.create_text(4, 4, anchor="nw", font=self.font, fill=DIM)

        self.text = tk.Canvas(self.root, width=WIDTH * self.cw, bg=bg,
                              highlightthickness=0, borderwidth=0)
        self.text.pack(pady=(0, self.ch // 2))
        self.items: dict[int, list] = {}
        self.morph = Morph(window=0.18, row_delay=0.02, char_delay=0.004, live_jitter=0.06,
                           live_window=0.18)
        self.hits: dict[tuple[int, int], tuple] = {}
        self.entry: tk.Entry | None = None
        self.animating = False
        self.eye: eyemod.Eye | None = None
        self.eye_box = None            # (col0, row0, cols, rows, bg) of the eye, in monitor cells
        self.cell = (1.0, 1.0)         # a monitor cell's size in preview pixels
        self.preview_origin = 0
        self.monitor_per_preview_px = 1.0
        self.eye_grid = {}
        self.preview_key = None

        self.refresh_status()
        self.refresh(first=True)
        self.root.bind("<Key>", self.on_key)
        self.text.bind("<Button-1>", self.on_click)
        self.root.protocol("WM_DELETE_WINDOW", self.on_close_button)
        self.later(2.0, self.poll_status)
        self.later(EYE_FRAME, self.eye_tick)
        threading.Thread(target=self.load_info, daemon=True).start()
        threading.Thread(target=self.load_scenes, daemon=True).start()

    # -- status and data ----------------------------------------------------------------------------
    def asked(self) -> tuple[str, ...]:
        return tuple(self.model.values[n] for n in AUTO)

    def load_info(self) -> None:
        asked = self.asked()
        info = sysinfo.collect(*(v or None for v in asked))
        ff = fastfetch_status(asked[0])
        self.later(0, lambda: self.set_info(info, ff, asked))

    def set_info(self, info: sysinfo.Info, ff: str, asked: tuple | None = None) -> None:
        if asked is not None and asked != self.asked():
            return                     # typed anew meanwhile: another answer is on its way
        self.info, self.accent = info, info.accent
        self.model.status["found"] = ff
        self.preview_key = None
        self.refresh()

    def load_scenes(self) -> None:
        try:
            scenes = self.actions.scenes()
        except (OSError, subprocess.SubprocessError):
            scenes = []
        self.later(0, lambda: self.set_scenes(scenes))

    def set_scenes(self, scenes: list[Scene]) -> None:
        self.model.scenes = scenes
        if not scenes:
            self.model.status["no_scenes"] = NO_PROGRAM
        self.refresh()

    def refresh_status(self) -> None:
        s = self.model.status
        s["running"] = self.actions.running()
        if self.before_try is None and time.monotonic() >= self.settled:
            self.on = bool(s["running"])
        s["autostart"] = self.actions.autostart_enabled()
        s["distro_accent"] = self.info.accent
        problem = display.session_problem(os.environ)
        s["session"] = "Wayland: needs an X11 session" if problem and "Wayland" in problem else ""

    def poll_status(self) -> None:
        self.refresh_status()
        self.refresh()
        self.later(2.0, self.poll_status)

    # -- colours ------------------------------------------------------------------------------------
    def colour(self, seg: Segment) -> str:
        accent = self.model.values["accent"] or self.accent
        return {"title": accent, "section": accent, "key": accent, "accent": accent,
                "value": FG, "focus": "#ffffff", "button": FG, "dim": DIM, "ok": OK,
                "warn": WARN, "swatch": seg.colour or DIM}.get(seg.role, FG)

    # -- drawing --------------------------------------------------------------------------------------
    def refresh(self, first: bool = False) -> None:
        self.update_preview()          # first: it sets the "now N pt" hint the lines show
        lines = self.model.lines()
        grid, self.hits = {}, {}
        for r, line in enumerate(lines):
            for seg in line:
                colour = self.colour(seg)
                for k, ch in enumerate(seg.text):
                    if seg.col + k >= WIDTH:
                        break
                    if ch != " ":
                        grid[(r, seg.col + k)] = (ch, colour)
                    if seg.hit is not None:
                        self.hits[(r, seg.col + k)] = seg.hit
        self.text.configure(height=len(lines) * self.ch)
        bg = self.model.values["bg"]
        for widget in (self.root, self.preview, self.text):
            widget.configure(bg=bg)
        now = time.monotonic()
        if self.morph.set_target(grid, now, "view" if first else "live"):
            self.start_animation()

    def start_animation(self) -> None:
        if not self.animating:
            self.animating = True
            self.animate()

    def animate(self) -> None:
        now = time.monotonic()
        self.draw(self.morph.render(now))
        if self.morph.animating(now):
            self.later(FRAME, self.animate)
        else:
            self.draw(self.morph.render(now))
            self.animating = False

    def draw(self, ops) -> None:
        by_row: dict[int, list] = {}
        for op in ops:
            by_row.setdefault(op.row, []).append(op)
        for row in set(self.items) | set(by_row):
            pool = self.items.setdefault(row, [])
            row_ops = by_row.get(row, [])
            while len(pool) < len(row_ops):
                pool.append([self.text.create_text(0, 0, anchor="nw", text="", font=self.font), None])
            for slot, op in zip(pool, row_ops):
                state = (op.col, op.text, op.color)
                if slot[1] != state:
                    bold = op.color == (self.model.values["accent"] or self.accent) and row in (0,)
                    self.text.coords(slot[0], op.col * self.cw, op.row * self.ch)
                    self.text.itemconfigure(slot[0], text=op.text, fill=op.color,
                                            font=self.bold if bold else self.font)
                    slot[1] = state
            for slot in pool[len(row_ops):]:
                if slot[1] is not None:
                    self.text.itemconfigure(slot[0], text="")
                    slot[1] = None

    # -- the miniature --------------------------------------------------------------------------------
    def update_preview(self) -> None:
        v = self.model.values
        mon = self.model.resolve_monitor() or display.Monitor("?", 1920, 1080, 0, 0)
        key = (mon, v["views"][0], v["font_size"], v["font"], v["bg"], v["accent"], v["eye"],
               id(self.info))
        if key == self.preview_key:
            return
        self.preview_key = key
        W = WIDTH * self.cw
        scale = min(W / mon.width, PREVIEW_MAX_H / mon.height)
        pw, ph = max(1, round(mon.width * scale)), max(1, round(mon.height * scale))
        self.preview.configure(height=ph)
        info = self.info
        if v["accent"]:
            info = sysinfo.Info(info.title, info.lines, info.logo, v["accent"], info.source)
        probe = livestats.Snapshot(12.0, 1, 1, 4 * 10 ** 6, (0.42, 0.38, 0.35))
        hist = [12, 30, 18, 44, 25, 9, 61, 38, 20, 15] * 6
        panels = {"card": views.card_panel(info), "hardware": views.hardware_panel(info),
                  "stats": views.stats_panel(info, probe, hist, hist, datetime.now())}
        if "you" in v["views"]:
            panels["you"] = views.you_panel(info)

        def measure(size: int) -> tuple[int, int]:
            f = tkfont.Font(family=v["font"], size=size)
            return f.measure("M"), f.metrics("linespace")
        size = v["font_size"]
        if size == "auto":
            size = display.fit_font_size(*views.content_size(info, list(panels.values()), v["eye"]),
                                         mon.width, mon.height, measure)
            self.model.status["auto_font_size"] = size
        cw, ch = measure(size)
        cols, rows = mon.width // cw, mon.height // ch
        layout = views.Layout.fit(cols, rows, info, list(panels.values()), eye=v["eye"])
        grid = layout.grid(info, panels[v["views"][0]], logo=not v["eye"])
        self.cell = (cw * scale, ch * scale)
        self.preview_origin = ox = (W - pw) // 2
        self.monitor_per_preview_px = 1 / scale
        bg = v["bg"]
        img = tk.PhotoImage(width=W, height=ph)
        img.put(bg, to=(0, 0, W, ph))
        self.paint(img, grid, bg)
        self.image = img
        self.preview.itemconfigure(self.preview_item, image=img)
        self.preview.delete("frame")
        self.preview.create_rectangle(ox, 0, ox + pw - 1, ph - 1, outline=DIM, tags="frame")
        self.preview.itemconfigure(self.preview_label, text=f" {mon.name} {mon.width}x{mon.height}")
        self.preview.coords(self.preview_label, ox + 4, 4)
        self.preview.tag_raise(self.preview_label)
        self.eye_grid = {}
        if v["eye"]:
            w, h = views.logo_box(info, eye=True)
            shape = eyemod.EyeShape.make(w, h, ch / cw)
            self.eye = eyemod.Eye(shape, info.accent, bg)
            self.eye_box = (layout.col0, layout.row0, w, h, bg)
            self.eye_tick(force=True)
        else:
            self.eye = None

    def paint(self, img: tk.PhotoImage, grid: dict, bg: str, clear_box=None) -> None:
        sx, sy = self.cell
        ox = self.preview_origin
        if clear_box is not None:
            c0, r0, w, h = clear_box
            img.put(bg, to=(ox + int(c0 * sx), int(r0 * sy),
                            ox + int((c0 + w) * sx) + 1, int((r0 + h) * sy) + 1))
        for (r, c), (glyph, colour) in grid.items():
            ink = INK.get(glyph, 0.6)
            if ink <= 0:
                continue
            x0, y0 = ox + int(c * sx), int(r * sy)
            x1, y1 = ox + max(int((c + 1) * sx), int(c * sx) + 1), max(int((r + 1) * sy), int(r * sy) + 1)
            img.put(blend(colour, bg, ink), to=(x0, y0, x1, y1))

    def eye_tick(self, force: bool = False) -> None:
        if self.eye is not None:
            c0, r0, w, h, bg = self.eye_box
            sx, sy = self.cell
            px = self.root.winfo_pointerx() - self.preview.winfo_rootx()
            py = self.root.winfo_pointery() - self.preview.winfo_rooty()
            ex = self.preview_origin + (c0 + w / 2) * sx
            ey = (r0 + h / 2) * sy
            # the cursor's offset in preview pixels, read as the same offset on the monitor
            f = self.monitor_per_preview_px
            dx, dy = (px - ex) * f, (py - ey) * f
            if ROWS[self.model.focus].name == "weirdness":
                dx, dy = -200.0, 1400.0        # it cannot help looking at that row
            self.eye.step(time.monotonic(), dx, dy)
            if force or self.eye.busy():
                grid = self.eye.grid(c0, r0)
                if grid != self.eye_grid:
                    self.paint(self.image, grid, bg, clear_box=(c0, r0, w, h))
                    self.eye_grid = grid
        if not force:
            self.later(EYE_FRAME, self.eye_tick)

    # -- input ----------------------------------------------------------------------------------------
    def on_key(self, e) -> None:
        if self.entry is not None:
            return
        m, k = self.model, e.keysym
        if k != "Escape":
            self.closing = False
        action = None
        if k in ("Up", "ISO_Left_Tab") or (k == "Tab" and e.state & 1):
            m.move(-1)
        elif k in ("Down", "Tab"):
            m.move(+1)
        elif k == "Left":
            action = m.change(-1)
        elif k == "Right":
            action = m.change(+1)
        elif k == "space":
            action = m.toggle()
        elif k == "Return":
            if m.editable():
                self.begin_edit()
                return
            action = m.toggle()
        elif k == "F2":
            m.turn_page((m.page + 1) % len(PAGES))
        elif k == "s" and e.state & 4:
            action = "apply"
        elif k == "Escape":
            action = "close"
        self.perform(action)

    def on_close_button(self) -> None:
        """The title bar's: as Escape, but what is being typed counts as a change."""
        self.end_edit(commit=True)
        self.perform("close")

    def on_click(self, e) -> None:
        self.closing = False
        if self.entry is not None:
            self.end_edit(commit=True)
        r, c = int(e.y // self.ch), int(e.x // self.cw)
        hit = self.hits.get((r, c))
        if hit is None:
            return
        index, what = hit
        m = self.model
        if index in FOCUSABLE:
            m.focus = index
        action = None
        if what == "dec":
            action = m.change(-1, index)
        elif what == "inc":
            action = m.change(+1, index)
        elif what == "toggle":
            action = m.toggle(index)
        elif what in ("start", "stop", "apply", "close", "play", "end"):
            action = what
        elif what == "edit":
            self.begin_edit()
            return
        elif isinstance(what, tuple) and what[0] == "page":
            m.turn_page(what[1])
        elif isinstance(what, tuple) and what[0] == "view":
            m.toggle(index, view=what[1])
        self.perform(action)

    def begin_edit(self) -> None:
        m = self.model
        row = self.row_of_focus()
        self.entry = tk.Entry(self.text, font=self.font, bg="#1b1f27", fg="#ffffff",
                              insertbackground="#ffffff", relief="flat", width=30,
                              borderwidth=0, highlightthickness=0)    # one row tall, no more
        self.entry.insert(0, m.edit_text())
        self.entry.select_range(0, "end")
        self.text.create_window(23 * self.cw, row * self.ch, anchor="nw", window=self.entry,
                                tags="editor")
        self.entry.focus_set()
        self.entry.bind("<Return>", self.on_entry_key)
        self.entry.bind("<KP_Enter>", self.on_entry_key)
        self.entry.bind("<Escape>", self.on_entry_key)

    def on_entry_key(self, e) -> str:
        """Enter keeps the typed value, Escape drops it. "break": the key ends here and does not
        go on to the window's own key binding (Enter opened the field again and
        Escape closed the window)."""
        self.end_edit(commit=e.keysym != "Escape")
        return "break"

    def end_edit(self, commit: bool) -> None:
        if self.entry is None:
            return
        text = self.entry.get()
        self.text.delete("editor")
        self.entry.destroy()
        self.entry = None
        self.root.focus_set()
        asked = self.asked()
        if commit:
            self.model.set_text(text)
        if self.asked() != asked:      # the miniature shows what fastfetch says to that
            threading.Thread(target=self.load_info, daemon=True).start()
        self.refresh()

    def row_of_focus(self) -> int:
        for r, line in enumerate(self.model.lines()):
            for seg in line:
                if seg.hit and seg.hit[0] == self.model.focus:
                    return r
            if line and line[0].text == "›":
                return r
        return 0

    def perform(self, action: str | None) -> None:
        a, m = self.actions, self.model
        if action == "autostart":
            a.set_autostart(not m.status.get("autostart"))
            m.message = ("starts at login" if not m.status.get("autostart")
                         else "no longer starts at login")
        elif action == "start":
            if m.dirty:
                a.save(m.values)
                m.mark_saved()
            self.settle()
            replace = self.on or bool(m.status.get("running")) or self.before_try is not None
            self.forget_try()
            m.message = "starting…" if self.started(replace) else self.problem
        elif action == "play":
            self.play()
        elif action == "end":
            m.message = "the scene ends" if self.end_try() else "no scene is playing"
        elif action == "stop":
            self.forget_try()
            self.stop()
            m.message = "stopping…"
            self.later(3.2, self.after_stop)
        elif action == "forget":
            m.message = ("everything forgotten. who are you?" if a.forget()
                         else "there was nothing to forget")
        elif action == "apply" and self.refuses():
            m.message = "I'm sorry. I'm afraid I can't do that."
            self.later(1.8, lambda: self.perform("apply"))
        elif action == "apply":
            a.save(m.values)
            m.mark_saved()
            if self.end_try():
                m.message = "saved; the scene ends"
            elif self.on:
                m.message = ("saved; the background restarts with the new settings" if self.started(True)
                             else "saved. " + self.problem)
            else:
                m.message = "saved"
        elif action == "close":
            if m.dirty and not self.closing:
                self.closing = True
                m.message = "unsaved changes: Esc or closing again drops them, Ctrl+S saves"
            else:
                self.close()
                return
        if action in ("autostart", "start", "stop", "apply", "play", "end"):
            self.later(0.6, self.refresh_status)
            self.refresh_status()
        self.refresh()

    # -- trying a scene -----------------------------------------------------------------------------
    def play(self) -> None:
        a, m = self.actions, self.model
        name = m.scene_name()
        if not name:
            m.message = NO_PROGRAM if "no_scenes" in m.status else "one moment…"
            return
        self.settle()
        self.refresh_status()
        try:
            # Watch counts only once it was applied
            a.play(dict(m.values, watch=m.saved["watch"]), name)
        except OSError as e:
            m.message = why(e)
            return
        if self.before_try is None:
            self.before_try = self.on
        m.playing = name
        m.message = f"{name} begins in a few seconds and comes again until you press Stop"

    def forget_try(self) -> bool | None:
        before, self.before_try, self.model.playing = self.before_try, None, ""
        return before

    def end_try(self) -> bool:
        """The background goes on as set, or is off again if it was. False: nothing played."""
        before = self.forget_try()
        if before is None:
            return False
        if before:
            self.started(True)
        else:
            self.stop()
        return True

    def stop(self) -> None:
        """Stopping waits for the background to close its window: not on the UI thread. No daemon: the
        window may be closed meanwhile."""
        self.settle()
        self.on, self.settled = False, time.monotonic() + SETTLE
        self.stopper = threading.Thread(target=self.actions.stop)
        self.stopper.start()

    def settle(self) -> None:
        """What is started now must not be hit by a stop still under way (a moment; 3 s if it hangs)."""
        if self.stopper is not None:
            self.stopper.join(control.STOP_GRACE + 2)

    def started(self, replace: bool) -> bool:
        self.settle()
        try:
            self.actions.start(replace=replace)
            self.on, self.settled = True, time.monotonic() + SETTLE
            return True
        except OSError as e:
            self.problem = why(e)
            return False

    def refuses(self) -> bool:
        """Turning a haunted background down: the eye objects, once, and then does as it is told."""
        old, new = self.model.saved, self.model.values
        if self.refused or "films" not in old["packs"] or LEVELS.index(old["weirdness"]) < 3 \
                or LEVELS.index(new["weirdness"]) >= LEVELS.index(old["weirdness"]):
            return False
        self.refused = True
        return True

    def after_stop(self) -> None:
        self.refresh_status()
        if self.model.message == "stopping…":
            self.model.message = ("stopped" if not self.model.status.get("running")
                                  else "it did not stop")
            self.refresh()

    def close(self) -> None:
        self.end_try()
        self.root.destroy()

    def run(self) -> None:
        self.root.mainloop()


def main(argv: list[str] | None = None) -> int:
    import argparse
    argparse.ArgumentParser(
        prog="stareback-settings",
        description="The settings window for stareback: launch at login, start and stop, "
        "monitor, views, look and frame rates. Arrows select and change, Space toggles, Enter "
        "types a value, Ctrl+S applies, Esc closes.").parse_args(argv)
    problem = display.session_problem(os.environ)
    if problem and "DISPLAY" in problem:
        print(f"stareback-settings: {problem}", file=sys.stderr)
        return 2
    SettingsWindow().run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
