"""The real settings window with fake actions; needs an X display (skipped without one)."""
import os
import time
from pathlib import Path

import pytest

import tkinter.font as tkfont
from types import SimpleNamespace

from stareback import config, display, sysinfo, views
from stareback.display import Monitor
from stareback.settings_model import ROWS
from stareback.weird import Scene

pytestmark = pytest.mark.skipif(not os.environ.get("DISPLAY"), reason="needs an X display")
FIX = Path(__file__).parent / "fixtures"


class FakeActions:
    def __init__(self):
        self.calls, self.pid, self.auto = [], None, False

    def running(self):
        return self.pid

    def autostart_enabled(self):
        return self.auto

    def set_autostart(self, on):
        self.calls.append(("autostart", on))
        self.auto = on

    def save(self, values):
        self.calls.append(("save", dict(values)))

    def forget(self):
        self.calls.append(("forget",))
        return True

    def start(self, replace=False):
        self.calls.append(("start", replace))
        self.pid = 4242

    def scenes(self):
        return []

    def play(self, values, scene):
        self.calls.append(("play", scene, values["real_colour"]))
        self.watch = values["watch"]
        self.pid = 4243

    def stop(self):
        self.calls.append(("stop",))
        self.pid = None


@pytest.fixture
def window(monkeypatch):
    from stareback import settings_tk
    monkeypatch.setattr(settings_tk.SettingsWindow, "load_info", lambda self: None)
    monkeypatch.setattr(settings_tk.SettingsWindow, "load_scenes", lambda self: None)
    title, lines = sysinfo.parse_info((FIX / "ff-info-pipe.txt").read_text())
    logo = sysinfo.parse_ansi((FIX / "ff-logo-ubuntu.ansi").read_text())
    info = sysinfo.Info(title, lines, logo, sysinfo.dominant_colour(logo))
    actions = FakeActions()
    w = settings_tk.SettingsWindow(actions, dict(config.defaults()),
                                   [Monitor("DP-2", 3440, 1440, 1440, 635, primary=True)], info)
    w.root.withdraw()
    yield w, actions
    w.root.destroy()


def test_apply_saves_and_restarts_only_a_running_background(window):
    w, a = window
    w.model.values["period"] = 30.0
    w.perform("apply")
    assert a.calls == [("save", dict(w.model.values))] and not w.model.dirty
    a.pid = 4242
    w.refresh_status()
    w.model.values["eye"] = False
    w.perform("apply")
    assert a.calls[-1] == ("start", True)               # --replace on the running one


@pytest.mark.parametrize("name", views.VIEWS)
def test_each_view_can_be_the_only_one(window, name):
    w, _ = window
    w.model.values["views"] = (name,)
    w.refresh()                                          # KeyError: 'you' in 0.4.0's first build
    w.model.values["views"] = ("card", name)
    w.refresh()


def test_autostart_start_and_stop_go_to_the_actions(window):
    w, a = window
    w.perform("autostart")
    assert a.calls == [("autostart", True)] and w.model.status["autostart"] is True
    w.perform("autostart")                               # and off again
    assert a.calls[-1] == ("autostart", False) and w.model.status["autostart"] is False
    w.perform("autostart")
    w.perform("start")
    assert a.calls[-1] == ("start", False) and w.model.status["running"] == 4242
    w.perform("stop")
    w.stopper.join(2)
    w.refresh_status()
    assert a.calls[-1] == ("stop",) and w.model.status["running"] is None


def key(w, keysym, state=0):
    w.on_key(SimpleNamespace(keysym=keysym, state=state, widget=w.root))


def entry_key(w, keysym):
    """A key in the typing field, dispatched as Tk does (a hidden window gets no real keys):
    the field's own binding first, the window's only if that did not return "break"."""
    assert w.entry.bindtags()[0] == str(w.entry)
    ev = SimpleNamespace(keysym=keysym, state=0, widget=w.entry)
    if w.entry.bind(f"<{keysym}>") and w.on_entry_key(ev) == "break":
        return
    w.on_key(ev)


def focus(w, name):
    w.model.focus = next(i for i, r in enumerate(ROWS) if r.name == name)


def test_the_miniature_has_the_eye_and_follows_the_settings(window):
    w, _ = window
    # the size depends on the screen's DPI, so check the rule, not a number
    size = w.model.status["auto_font_size"]
    f = tkfont.Font(family=w.model.values["font"], size=size)
    cw, ch = f.measure("M"), f.metrics("linespace")
    cols, rows = views.content_size(w.info, [views.card_panel(w.info),
                                             views.hardware_panel(w.info)], True)
    assert cols * cw <= 3440 * display.FILL_MAX_WIDTH and rows * ch <= 1440 * display.FILL_MAX_HEIGHT
    assert cw >= display.MIN_CELL[0] or cols * cw > 3440 * display.FILL_WIDTH
    assert w.eye is not None
    w.model.values["eye"] = False
    w.refresh()
    assert w.eye is None
    w.model.values["monitor"] = "nope"
    w.refresh()                                         # an unknown monitor: no crash


def test_enter_and_escape_in_the_typing_field_end_only_the_typing(window):
    # the keys went on to the window: Enter opened the field again, Escape closed
    # the window and lost the unsaved changes
    w, a = window
    focus(w, "font")
    key(w, "Return")
    assert w.entry is not None
    w.entry.delete(0, "end")
    w.entry.insert(0, "Liberation Mono")
    entry_key(w, "Return")
    assert w.entry is None and w.model.values["font"] == "Liberation Mono"
    key(w, "Return")
    w.entry.insert(0, "xx")
    entry_key(w, "Escape")
    assert w.entry is None and w.root.winfo_exists() and w.model.values["font"] == "Liberation Mono"


def test_escape_with_unsaved_changes_asks_once_then_closes(window, monkeypatch):
    w, a = window
    closed = []
    monkeypatch.setattr(w, "close", lambda: closed.append(True))
    focus(w, "period")
    key(w, "Right")
    assert w.model.dirty
    key(w, "Escape")
    assert closed == [] and "unsaved" in w.model.message
    key(w, "Down")                                       # anything else: ask again next time
    key(w, "Escape")
    assert closed == [] and "unsaved" in w.model.message
    key(w, "Escape")
    assert closed == [True]


def test_the_title_bar_s_close_button_asks_like_escape(window, monkeypatch):
    w, a = window
    closed = []
    monkeypatch.setattr(w, "close", lambda: closed.append(True))
    button = w.root.tk.call("wm", "protocol", w.root._w, "WM_DELETE_WINDOW")
    focus(w, "font")
    key(w, "Return")
    w.entry.delete(0, "end")
    w.entry.insert(0, "Liberation Mono")                 # still in the typing field
    w.root.tk.eval(button)
    assert closed == [] and "unsaved" in w.model.message and w.model.values["font"] == "Liberation Mono"
    w.root.tk.eval(button)
    assert closed == [True]
    w.model.mark_saved()
    w.closing = False
    w.root.tk.eval(button)                               # nothing to lose: at once
    assert closed == [True, True]


@pytest.mark.parametrize("keysym", ["Return", "KP_Enter"])
def test_both_enter_keys_keep_what_was_typed(window, keysym):
    w, _ = window
    focus(w, "logo")
    key(w, "Return")
    w.entry.insert(0, "arch")
    assert w.entry.bind(f"<{keysym}>")
    entry_key(w, keysym)
    assert w.entry is None and w.model.values["logo"] == "arch"


@pytest.mark.parametrize("error, says", [
    (FileNotFoundError(2, "No such file or directory", "/usr/bin/stareback"), "not installed"),
    (PermissionError(13, "Permission denied", "/usr/bin/stareback"), "Permission denied (/usr/bin/stareback)"),
    (OSError(28, "No space left on device"), "could not start it: No space left on device"),
])
def test_play_start_and_apply_say_what_went_wrong(window, monkeypatch, error, says):
    from stareback import autostart
    monkeypatch.setattr(autostart, "command", lambda: ["/usr/bin/stareback"])
    w, a = window
    w.set_scenes([Scene("angel", "be not afraid")])

    def fails(*_, **__):
        raise error
    a.play = a.start = fails
    w.perform("play")
    assert says in w.model.message and w.model.playing == ""
    w.perform("start")
    assert says in w.model.message
    w.on = True
    w.perform("apply")
    assert w.model.message.startswith("saved. ") and says in w.model.message


def test_keys_change_toggle_and_ctrl_s_applies(window):
    w, a = window
    focus(w, "eye")
    key(w, "space")
    assert w.model.values["eye"] is False
    focus(w, "period")
    key(w, "Right")
    assert w.model.values["period"] == 90.0
    key(w, "s", state=4)
    assert a.calls == [("save", dict(w.model.values))] and not w.model.dirty


def test_a_click_on_a_value_arrow_changes_it(window):
    w, a = window
    (r, c), (index, _) = next(((rc, hit) for rc, hit in w.hits.items()
                               if hit[1] == "inc" and ROWS[hit[0]].name == "period"))
    w.on_click(SimpleNamespace(x=c * w.cw + 1, y=r * w.ch + 1))
    assert w.model.values["period"] == 90.0 and w.model.focus == index


def test_start_saves_unsaved_changes_first_and_replaces_a_running_one(window):
    w, a = window
    w.model.values["period"] = 30.0
    w.perform("start")
    assert a.calls == [("save", dict(w.model.values)), ("start", False)]
    w.refresh_status()
    w.perform("start")
    assert a.calls[-1] == ("start", True)


def test_stop_does_not_block_the_window(window):
    w, a = window
    a.pid = 4242
    w.refresh_status()
    w.perform("stop")
    assert "stopping" in w.model.message
    w.stopper.join(2)
    assert a.calls == [("stop",)]
    w.after_stop()
    assert w.model.message == "stopped"


def test_f2_turns_the_page_and_forget_goes_to_the_actions(window):
    w, a = window
    key(w, "F2")
    assert ROWS[w.model.focus].name == "weirdness"
    focus(w, "forget")
    key(w, "space")
    assert a.calls == [("forget",)] and "forgotten" in w.model.message
    key(w, "F2")
    assert w.model.page == 2
    key(w, "F2")
    assert w.model.page == 0


def test_a_haunted_background_objects_once_and_then_obeys(window, monkeypatch):
    w, a = window
    later = []
    monkeypatch.setattr(w, "later", lambda seconds, call: later.append(call))
    w.model.values["weirdness"] = "unhinged"
    w.model.mark_saved()
    w.model.values["weirdness"] = "off"
    w.perform("apply")
    assert a.calls == [] and "afraid" in w.model.message
    later[0]()
    assert a.calls[0] == ("save", dict(w.model.values)) and not w.model.dirty


def test_a_tried_scene_leaves_the_background_as_it_was(window):
    w, a = window
    focus(w, "scene")
    key(w, "space")
    assert a.calls == [] and "moment" in w.model.message    # the program has not said yet what it has
    w.set_scenes([Scene("angel", "be not afraid"), Scene("dvd", "a logo")])
    w.model.values["real_colour"] = "blue"                  # not saved, but it counts for the try
    key(w, "space")
    assert a.calls == [("play", "angel", "blue")] and w.model.playing == "angel" and w.model.dirty
    key(w, "Right")
    key(w, "space")
    w.perform("end")                                        # it was off before both
    w.stopper.join(2)
    assert a.calls[1:] == [("play", "dvd", "blue"), ("stop",)] and w.model.playing == ""
    a.calls.clear()
    w.perform("end")
    assert a.calls == [] and "no scene" in w.model.message
    w.settled = 0.0
    a.pid = 4242
    w.refresh_status()
    w.perform("play")
    w.perform("end")                                        # it ran before: it goes on
    assert a.calls == [("play", "dvd", "blue"), ("start", True)]


def test_apply_start_and_closing_end_a_tried_scene(window, monkeypatch):
    w, a = window
    w.set_scenes([Scene("angel", "be not afraid")])
    a.pid = 4242
    w.refresh_status()
    w.perform("play")
    w.perform("apply")
    assert [c[0] for c in a.calls] == ["play", "save", "start"] and w.before_try is None
    a.calls.clear()
    w.perform("play")
    w.perform("start")
    assert a.calls[-1] == ("start", True) and w.before_try is None
    a.calls.clear()
    w.perform("play")
    monkeypatch.setattr(w.root, "destroy", lambda: None)
    w.close()
    assert a.calls[-1] == ("start", True)
    monkeypatch.undo()


def test_typing_another_program_asks_fastfetch_again(window, monkeypatch):
    w, a = window
    asked = []
    monkeypatch.setattr(w, "load_info", lambda: asked.append(w.asked()))
    focus(w, "logo")
    key(w, "Return")
    w.entry.insert(0, "arch")
    entry_key(w, "Return")
    for _ in range(100):
        if asked:
            break
        time.sleep(0.01)
    assert asked == [("", "arch", "")]
    old = w.info
    w.set_info(sysinfo.fallback(), "late", ("", "", ""))    # an answer to what was asked before
    assert w.info is old


def test_quick_presses_leave_the_background_as_the_last_one_said(window):
    """What is found running lags behind: the window goes by what it did itself."""
    w, a = window
    w.set_scenes([Scene("angel", "be not afraid")])
    lag = [None]
    a.running = lambda: lag[0]
    w.model.values["watch"] = "full"
    w.perform("play")
    lag[0] = 1                                              # the scene's program, found late
    w.perform("end")
    w.perform("play")
    w.perform("end")
    w.stopper.join(2)
    assert a.calls[-1] == ("stop",) and a.watch == "off"    # it was off, and Watch was not applied
    lag[0] = None
    w.perform("start")
    w.perform("play")
    w.perform("end")
    assert a.calls[-1] == ("start", True)                   # it had just been started
    w.perform("stop")
    lag[0] = 1
    w.perform("play")
    w.perform("end")
    w.stopper.join(2)
    assert a.calls[-1] == ("stop",)
