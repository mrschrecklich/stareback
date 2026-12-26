"""What the settings window shows and how keys and clicks change it; no Tk here, so it is tested
without a screen. The window (`settings_tk`) draws `Model.lines()` as monospace text and sends
key presses and clicks back as calls on the model.

The look follows the wallpaper's fastfetch card: `Key: value` lines, keys in the accent colour,
toggles as `[x]`, choices as `< value >`, numbers as a bar.
"""
from __future__ import annotations

from dataclasses import dataclass, field

from . import config
from .weird import LEVELS, Scene, button_line

WIDTH = 78                                   # characters across the window
KEY_W = 20                                   # and from a row's name to its value

STEPS = {
    "period": (10, 15, 20, 30, 45, 60, 90, 120, 300, 600, 1800, 3600),
    "fps": (10, 15, 20, 24, 30, 45, 60),
    "eye_fps": (5, 10, 15, 20, 30, 60),
    "info_refresh": (60, 120, 300, 600, 1800, 3600, 21600),
}
UNITS = {"period": "s", "fps": "fps", "eye_fps": "fps", "info_refresh": "s"}
FONT_SIZES = ("auto",) + tuple(range(8, 33))
BG_PRESETS = ("#0b0e14", "#000000", "#101418", "#1e1e2e", "#282828", "#002b36")
ACCENT_PRESETS = ("", "#e95420", "#1793d1", "#a6e22e", "#ef2929", "#ad7fa8", "#fce94f",
                  "#34e2e2")


@dataclass
class Row:
    kind: str            # section, toggle, choice, steps, views, text, colour, status, buttons
    label: str
    name: str = ""       # the config field, or the status key
    help: str = ""
    options: tuple = ()  # flags: the words this row shows
    page: int = 0        # which page of the window it is on


PAGES = ("General", "Weirdness", "Advanced")
ROWS = (
    Row("section", "Startup"),
    Row("toggle", "Launch at login", "autostart", "start the background when you log in"),
    Row("buttons", "Background", "running", "start or stop it now"),
    Row("section", "Where and what"),
    Row("choice", "Monitor", "monitor", "which screen it covers"),
    Row("views", "Views", "views", "the views it rotates through"),
    Row("steps", "Seconds per view", "period", "how long each view stays"),
    Row("choice", "Centre", "eye", "the eye that follows the cursor, or the distro logo"),
    Row("section", "Look"),
    Row("text", "Font", "font", "a monospace font family; Enter to type"),
    Row("choice", "Font size", "font_size", "auto fits the monitor"),
    Row("colour", "Background", "bg", "Left/Right for presets, Enter to type #rrggbb"),
    Row("colour", "Accent", "accent", "auto takes the distro logo's colour"),
    Row("section", "How weird", page=1),
    Row("pick", "Weirdness", "weirdness", "how often something odd happens, and how odd", page=1),
    Row("pick", "Tone", "tone", "creepy, sarcastic, chaos, or a narrator who knows your name", page=1),
    Row("pick", "Eyes", "eyes", "small ones; growing: one by one over a day; random: they come and go", page=1),
    Row("section", "What may happen", page=1),
    Row("switch", "Moods", "moods", "sleepy, bloodshot under load, odd pupils", page=1),
    Row("switch", "Eyes may turn real", "real_eyes", "a real eye looks at you for a while. flickers", page=1),
    Row("switch", "Glitches", "glitches", "torn rows, melting text. never faster than 3 flashes a second", page=1),
    Row("switch", "Messages", "messages", "whispers, lies in the panel, comments; needed for most references", page=1),
    Row("flags", "References", "packs", "Left/Right picks one, Space switches it", ("spongebob", "films", "memes", "music"), 1),
    Row("flags", "", "packs", "Left/Right picks one, Space switches it", ("games", "childhood", "internet"), 1),
    Row("scene", "Try a scene", "scene", "plays one over and over until Stop, whatever the settings say", page=1),
    Row("section", "What it knows about you", page=1),
    Row("pick", "Facts", "facts", "in the \"you\" view (General, Views) and in comments; mixed never says which", page=1),
    Row("pick", "Watch", "watch", "", page=1),
    Row("text", "Never mention", "never_mention", "programs and words it ignores, with commas; Enter to type", page=1),
    Row("press", "Memory", "forget", "deletes today's totals, achievements and the eye's age", page=1),
    Row("press", "The button", "button", "it does nothing", page=1),
    Row("section", "fastfetch", page=2),
    Row("status", "Found", "found", page=2),
    Row("text", "Program", "fastfetch", "a path if it is not on PATH; Enter to type, empty is auto", page=2),
    Row("text", "Distro logo", "logo", "another distro's logo by name, as arch; empty is auto", page=2),
    Row("text", "Lines", "structure", "which ones and their order, as title:separator:os:cpu; empty is auto", page=2),
    Row("steps", "Runs again every", "info_refresh", "how often fastfetch runs again", page=2),
    Row("section", "Frame rates", page=2),
    Row("steps", "Text", "fps", "frames a second while text scrambles", page=2),
    Row("steps", "Eye", "eye_fps", "frames a second while the eye moves; a real eye has its own 60", page=2),
    Row("section", "The real eye", page=2),
    Row("pick", "Colour", "real_colour", "auto: another one each time; black comes from the level odd on", page=2),
    Row("pick", "Light", "real_light", "auto: cold by day, warm at night, now and then infrared", page=2),
)
WATCH_HELP = {
    "off": "counts nothing about you: every fact is invented",
    "basic": "counts keys (never which) and clicks, and time per program; stays on this PC",
    "full": "also websites (Firefox only) and file names; they show on the wallpaper",
}
AUTO = ("fastfetch", "logo", "structure")    # texts that may be empty: the program decides
SHOWN = {"thousand": "many"}                 # a setting's value under another name
PRESS = {"forget": "[ Forget everything ]", "button": "[ Press ]"}

FOCUSABLE = tuple(i for i, r in enumerate(ROWS) if r.kind not in ("section", "status"))


@dataclass
class Segment:
    col: int
    text: str
    role: str                     # title, section, key, value, dim, focus, ok, warn, swatch
    hit: tuple | None = None      # (row index, action) a click on it performs
    colour: str | None = None     # swatch: the colour shown


@dataclass
class Model:
    values: dict
    saved: dict = field(default_factory=dict)
    monitors: list = field(default_factory=list)      # display.Monitor
    status: dict = field(default_factory=dict)        # running, autostart, fastfetch, session
    focus: int = FOCUSABLE[0]
    view_cursor: int = 0
    message: str = ""
    presses: int = 0           # of the button
    scenes: list = field(default_factory=list)        # weird.Scene, as the program lists them
    scene: int = 0             # the one shown in "Try a scene"
    playing: str = ""          # the one that plays

    def __post_init__(self):
        if not self.saved:
            self.saved = dict(self.values)

    # -- state ----------------------------------------------------------------------------------
    @property
    def dirty(self) -> bool:
        return self.values != self.saved

    def monitor_choices(self) -> list[str]:
        names = [m.name for m in self.monitors]
        current = self.values["monitor"]
        return ["primary"] + names + ([current] if current not in names + ["primary"] else [])

    @property
    def page(self) -> int:
        return ROWS[self.focus].page

    def turn_page(self, page: int) -> None:
        if page != self.page:
            self.focus = next(i for i in FOCUSABLE if ROWS[i].page == page)
            self.message = ""

    # -- keys -------------------------------------------------------------------------------------
    def move(self, step: int) -> None:
        i = FOCUSABLE.index(self.focus)
        self.focus = FOCUSABLE[(i + step) % len(FOCUSABLE)]
        self.message = ""

    def change(self, step: int, index: int | None = None) -> str | None:
        """Left/Right (or a click on < >) on row `index` (default: the focused one). Returns an
        action for the window to carry out ('autostart', 'start', 'stop'), or None."""
        i = self.focus if index is None else index
        row = ROWS[i]
        v = self.values
        if row.kind == "toggle":
            return "autostart"
        if row.kind == "buttons":
            return "start" if step > 0 else "stop"
        if row.kind == "press":
            return self.press(row)
        if row.kind == "scene":
            if self.scenes:
                self.scene = (self.scene + step) % len(self.scenes)
                self.message = ""
            return None
        if row.kind == "flags":
            self.view_cursor = (self.view_cursor + step) % len(row.options)
        elif row.kind == "switch":
            v[row.name] = not v[row.name]
        elif row.kind == "pick":
            options = config.BY_NAME[row.name].options
            before = v[row.name]
            v[row.name] = cycle(options, before, step, wrap=row.name != "weirdness")
            if row.name == "weirdness" and LEVELS.index(v["weirdness"]) < LEVELS.index(before):
                self.message = "oh. ok."
        elif row.kind == "views":
            self.view_cursor = (self.view_cursor + step) % len(config.VIEWS)
        elif row.kind == "steps":
            v[row.name] = float(cycle(STEPS[row.name], v[row.name], step, wrap=False))
        elif row.name == "monitor":
            v["monitor"] = cycle(self.monitor_choices(), v["monitor"], step)
        elif row.name == "eye":
            v["eye"] = not v["eye"]
        elif row.name == "font_size":
            v["font_size"] = cycle(FONT_SIZES, v["font_size"], step, wrap=False)
        elif row.name == "bg":
            v["bg"] = cycle(BG_PRESETS, v["bg"], step)
        elif row.name == "accent":
            v["accent"] = cycle(ACCENT_PRESETS, v["accent"], step)
        return None

    def toggle(self, index: int | None = None, view: int | None = None) -> str | None:
        """Space (or a click on a box)."""
        i = self.focus if index is None else index
        row = ROWS[i]
        if row.kind == "views":
            name = config.VIEWS[self.view_cursor if view is None else view]
            if view is not None:
                self.view_cursor = view
            current = list(self.values["views"])
            if name in current:
                if len(current) == 1:
                    self.message = "at least one view stays on"
                    return None
                current.remove(name)
            else:
                current.append(name)
            self.values["views"] = tuple(n for n in config.VIEWS if n in current)
            return None
        if row.kind == "flags":
            k = min(self.view_cursor, len(row.options) - 1) if view is None else view
            self.view_cursor = k
            name, on = row.options[k], self.values[row.name]
            self.values[row.name] = tuple(n for n in config.BY_NAME[row.name].options
                                          if (n in on) != (n == name))
            return None
        if row.kind == "scene":
            return "end" if self.playing and self.playing == self.scene_name() else "play"
        if row.kind in ("toggle", "buttons", "switch", "pick", "press"):
            return self.change(+1, i)
        if row.kind == "choice" and row.name == "eye":
            self.values["eye"] = not self.values["eye"]
        return None

    def press(self, row: Row) -> str | None:
        if row.name == "button":
            self.presses += 1
            self.message = button_line(self.presses)
            return None
        return row.name

    def scene_name(self) -> str:
        return self.scenes[self.scene].name if self.scenes else ""

    def find_scene(self, text: str) -> str | None:
        """The scene of this name, or the first whose name begins with or has the text."""
        text = text.strip().lower()
        names = [s.name for s in self.scenes]
        for fits in (lambda n: n == text, lambda n: n.startswith(text), lambda n: text in n):
            k = next((k for k, n in enumerate(names) if fits(n)), None)
            if k is not None:
                self.scene, self.message = k, ""
                return None
        self.message = f"no scene is called {text!r}"
        return self.message

    def editable(self, index: int | None = None) -> bool:
        return ROWS[self.focus if index is None else index].kind in ("text", "colour", "scene")

    def edit_text(self, index: int | None = None) -> str:
        row = ROWS[self.focus if index is None else index]
        if row.kind == "scene":
            return self.scene_name()
        return config.format_value(config.BY_NAME[row.name], self.values[row.name])

    def set_text(self, text: str, index: int | None = None) -> str | None:
        """Typed text for a text or colour row; an error message if it is not valid."""
        row = ROWS[self.focus if index is None else index]
        if row.kind == "scene":
            return self.find_scene(text)
        if row.name in AUTO and text.strip().lower() == "auto":
            text = ""
        try:
            self.values[row.name] = config.parse_value(config.BY_NAME[row.name], text)
        except ValueError as e:
            self.message = f"{row.label}: {e}"
            return self.message
        self.message = ""
        return None

    def mark_saved(self) -> None:
        self.saved = dict(self.values)

    # -- what to draw -----------------------------------------------------------------------------
    def value_text(self, row: Row) -> list[Segment]:
        """The value part of a row, starting at column 0 (shifted by the caller)."""
        v, s, i = self.values, self.status, ROWS.index(row)
        if row.kind == "toggle":
            on = bool(s.get("autostart"))
            return [Segment(0, "[x]" if on else "[ ]", "value", (i, "toggle")),
                    Segment(4, "on" if on else "off", "ok" if on else "dim")]
        if row.kind == "buttons":
            pid = s.get("running")
            state = f"running (pid {pid})" if pid else "not running"
            return [Segment(0, f"{state:<22}", "ok" if pid else "dim"),
                    Segment(23, "[ Start ]", "button", (i, "start")),
                    Segment(33, "[ Stop ]", "button", (i, "stop"))]
        if row.kind == "views":
            out, col = [], 0
            for k, name in enumerate(config.VIEWS):
                box = "[x]" if name in v["views"] else "[ ]"
                role = "value" if not (self.focus == i and self.view_cursor == k) else "focus"
                out.append(Segment(col, f"{box} {name}", role, (i, ("view", k))))
                col += len(box) + len(name) + 3
            return out
        if row.kind == "flags":
            out, col = [], 0
            for k, name in enumerate(row.options):
                focus = self.focus == i and min(self.view_cursor, len(row.options) - 1) == k
                box = "[x]" if name in v[row.name] else "[ ]"
                out.append(Segment(col, f"{box} {name}", "focus" if focus else "value", (i, ("view", k))))
                col += len(box) + len(name) + 3
            return out
        if row.kind == "switch":
            on = v[row.name]
            return [Segment(0, "[x]" if on else "[ ]", "value", (i, "toggle")),
                    Segment(4, "on" if on else "off", "ok" if on else "dim")]
        if row.kind == "press":
            return [Segment(0, PRESS[row.name], "button", (i, "toggle"))]
        if row.kind == "pick":
            options = config.BY_NAME[row.name].options
            text = SHOWN.get(v[row.name], v[row.name])
            out = [Segment(0, "<", "dim", (i, "dec")), Segment(2, text, "value"),
                   Segment(3 + len(text), ">", "dim", (i, "inc"))]
            if row.name == "weirdness":
                k = options.index(v[row.name])
                out += [Segment(14, "━" * (4 * k), "accent"), Segment(14 + 4 * k, "─" * (4 * (len(options) - 1 - k)), "dim")]
            return out
        if row.kind == "steps":
            steps = STEPS[row.name]
            k = nearest(steps, v[row.name])
            filled = round(16 * (k + 1) / len(steps))
            return [Segment(0, "<", "dim", (i, "dec")),
                    Segment(2, "━" * filled, "accent"),
                    Segment(2 + filled, "─" * (16 - filled), "dim"),
                    Segment(19, f"{v[row.name]:g} {UNITS[row.name]}", "value"),
                    Segment(30, ">", "dim", (i, "inc"))]
        if row.kind == "choice":
            if row.name == "monitor":
                text = v["monitor"]
                mon = self.resolve_monitor()
                detail = f"{mon.width}x{mon.height}{'  primary' if mon.primary else ''}" if mon else "not connected"
                if text == "primary" and mon:
                    text = f"primary ({mon.name})"
            elif row.name == "eye":
                text, detail = ("eye", "follows the cursor") if v["eye"] else ("distro logo", "")
            else:
                text = str(v["font_size"])
                auto = s.get("auto_font_size")
                detail = f"now {auto} pt" if v["font_size"] == "auto" and auto else ""
            return [Segment(0, "<", "dim", (i, "dec")), Segment(2, text, "value"),
                    Segment(3 + len(text), ">", "dim", (i, "inc")),
                    Segment(6 + len(text), detail, "dim")]
        if row.kind == "colour":
            value = v[row.name]
            shown = value or s.get("distro_accent", "")
            text = value if value else f"auto ({shown})" if shown else "auto"
            return [Segment(0, "<", "dim", (i, "dec")), Segment(2, "[", "dim"),
                    Segment(3, "██", "swatch", colour=shown or None), Segment(5, "]", "dim"),
                    Segment(7, text, "value", (i, "edit")),
                    Segment(8 + len(text), ">", "dim", (i, "inc"))]
        if row.kind == "text":
            shown = v[row.name] or ("auto" if row.name in AUTO else "nothing")
            most = WIDTH - 3 - KEY_W
            cut = shown if len(shown) <= most else shown[:most - 1] + "…"
            return [Segment(0, cut, "value", (i, "edit"))]
        if row.kind == "scene":
            if not self.scenes:
                return [Segment(0, "none: " + s.get("no_scenes", "asking stareback for them…"), "dim", (i, "toggle"))]
            name = self.scene_name()
            return [Segment(0, "<", "dim", (i, "dec")), Segment(2, name, "value", (i, "edit")),
                    Segment(3 + len(name), ">", "dim", (i, "inc")),
                    Segment(23, "[ Play ]", "button", (i, "play")), Segment(33, "[ Stop ]", "button", (i, "end")),
                    Segment(43, f"{self.scene + 1} of {len(self.scenes)}", "dim")]
        if row.kind == "status":
            ff = s.get("found")
            return [Segment(0, ff[:WIDTH - 3 - KEY_W], "ok")] if ff else [
                Segment(0, "not found: showing the small fallback info", "warn")]
        return []

    def resolve_monitor(self):
        name = self.values["monitor"]
        if name == "primary":
            return next((m for m in self.monitors if m.primary), self.monitors[0] if self.monitors else None)
        return next((m for m in self.monitors if m.name == name), None)

    def lines(self) -> list[list[Segment]]:
        """The window's text below the preview, one list of segments per line."""
        out: list[list[Segment]] = []
        session = self.status.get("session")
        title = [Segment(1, "stareback", "title"), Segment(10, " settings", "key")]
        if session:
            title.append(Segment(WIDTH - len(session) - 1, session, "warn"))
        else:
            col = WIDTH - 1 - sum(len(p) + 5 for p in PAGES) + 1
            for k, name in enumerate(PAGES):
                title.append(Segment(col, f"[ {name} ]", "focus" if k == self.page else "dim", (-1, ("page", k))))
                col += len(name) + 5
        out.append(title)
        out.append([Segment(1, "─" * (WIDTH - 2), "dim")])
        for i, row in enumerate(ROWS):
            if row.page != self.page:
                continue
            if row.kind == "section":
                out.append([])
                out.append([Segment(1, row.label, "section")])
                continue
            focused = i == self.focus
            line = [Segment(1, "›" if focused else " ", "focus" if focused else "dim"),
                    Segment(3, f"{row.label}:" if row.label else "", "key")]
            for seg in self.value_text(row):
                seg.col += 3 + KEY_W
                if focused and seg.role == "value" and row.kind not in ("views", "flags"):
                    seg.role = "focus"
                line.append(seg)
            out.append(line)
        out.append([])
        out.append([Segment(1, "─" * (WIDTH - 2), "dim")])
        focused_row = ROWS[self.focus]
        hint = focused_row.help
        if focused_row.name == "watch":
            hint = WATCH_HELP[self.values["watch"]]
        elif focused_row.kind == "scene" and self.scenes:
            hint = self.scenes[self.scene].help
        out.append([Segment(1, (self.message or hint)[:WIDTH - 2], "warn" if self.message else "dim")])
        keys = "↑↓ select ←→ change  space toggle  enter type  F2 page"
        out.append([Segment(1, keys, "dim"),
                    Segment(WIDTH - 22, "[ Apply ]", "button" if self.dirty else "dim", (-1, "apply")),
                    Segment(WIDTH - 11, "[ Close ]", "button", (-1, "close"))])
        out.append([Segment(1, "unsaved changes: Apply saves them and restarts the background"
                            if self.dirty else "saved", "warn" if self.dirty else "dim")])
        return out


def nearest(options, value) -> int:
    return min(range(len(options)), key=lambda k: abs(options[k] - value))


def cycle(options, value, step: int, wrap: bool = True):
    options = list(options)
    numbers = [k for k, o in enumerate(options) if isinstance(o, (int, float))]
    if value in options:
        k = options.index(value)
    elif numbers and isinstance(value, (int, float)):
        # a value between or beyond the steps (typed, or from the file): the next step in the
        # direction pressed; none that way (past the last step): it stays
        ahead = [k for k in numbers if (options[k] > value if step > 0 else options[k] < value)]
        return options[min(ahead, key=lambda k: abs(options[k] - value))] if ahead else value
    else:
        k = 0 if step > 0 else len(options) - 1
        return options[k]
    k += step
    k = k % len(options) if wrap else max(0, min(len(options) - 1, k))
    return options[k]
