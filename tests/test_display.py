import subprocess

import pytest

from stareback import display
from stareback.display import Monitor, fit_font_size, parse_monitors, session_problem

XRANDR = """Monitors: 2
 0: +*DP-2 3440/790x1440/330+1440+635  DP-2
 1: +DP-4 1440/708x2560/398+0+0  DP-4
"""
# a laptop with an external screen whose primary is the second entry; one with no primary
XRANDR_LAPTOP = """Monitors: 2
 0: +eDP-1 1366/309x768/174+0+0  eDP-1
 1: +*HDMI-1 1920/527x1080/296+1366+0  HDMI-1
"""
XRANDR_NO_PRIMARY = """Monitors: 1
 0: +Virtual-1 1024/271x768/203+0+0  Virtual-1
"""


def test_parse_xrandr_listmonitors():
    assert parse_monitors(XRANDR) == [Monitor("DP-2", 3440, 1440, 1440, 635, primary=True),
                                      Monitor("DP-4", 1440, 2560, 0, 0)]


def test_a_monitor_goes_by_its_own_name_not_by_its_outputs():
    # the wallpaper knows only that one (display.rs); outputs come last, and there may be none
    text = "Monitors: 2\n 0: *Wall 3840/600x1080/340+0+0  DP-1 DP-2\n 1: +Virtual 800/1x600/1+3840+0\n"
    assert parse_monitors(text) == [Monitor("Wall", 3840, 1080, 0, 0, primary=True), Monitor("Virtual", 800, 600, 3840, 0)]


@pytest.mark.parametrize("env, says", [
    ({"XDG_SESSION_TYPE": "wayland", "DISPLAY": ":0"}, "Wayland"),
    ({"XDG_SESSION_TYPE": "x11"}, "no X display"),
    ({}, "no X display"),
])
def test_sessions_it_cannot_run_in_are_named(env, says):
    assert says in session_problem(env)


def test_x11_sessions_are_fine():
    assert session_problem({"XDG_SESSION_TYPE": "x11", "DISPLAY": ":0"}) is None
    assert session_problem({"DISPLAY": ":1"}) is None            # e.g. a plain X server


# DejaVu Sans Mono cell (width, height) in pixels per point size, measured with Tk;
# not monotonic (hinting)
DEJAVU = {6: (5, 8), 7: (6, 9), 8: (6, 10), 9: (7, 13), 10: (7, 13), 11: (9, 15), 12: (8, 16),
          13: (11, 17), 14: (12, 18), 15: (10, 20), 16: (10, 20), 17: (11, 21), 18: (12, 24),
          19: (12, 23), 20: (14, 28), 21: (13, 26), 22: (18, 30), 23: (15, 28), 24: (15, 30)}
CONTENT = (150, 27)                     # the real card/hardware/stats content on one PC


def dejavu(size):
    return DEJAVU.get(size, (round(size * 0.65), round(size * 1.25)))


def test_font_gives_the_look_approved_on_the_ultrawide():
    assert fit_font_size(*CONTENT, 3440, 1440, dejavu) == 15


@pytest.mark.parametrize("w, h", [(1366, 768), (1920, 1080), (3840, 2160), (1440, 2560),
                                  (1280, 1024)])
def test_other_monitors_get_a_readable_size_that_fits(w, h):
    size = fit_font_size(*CONTENT, w, h, dejavu)
    cw, ch = dejavu(size)
    assert CONTENT[0] * cw <= w * 0.95 and CONTENT[1] * ch <= h * 0.9
    assert cw >= 8                                    # readable on every one of these


def test_the_size_changes_smoothly_with_the_monitor_width():
    # a fallback rule made 2660 px wide monitors get 25 pt and 2670 px ones 12 pt
    widths = range(1200, 4001, 10)
    cells = [dejavu(fit_font_size(*CONTENT, w, 1440, dejavu))[0] for w in widths]
    jumps = [(w, a, b) for w, a, b in zip(widths, cells, cells[1:]) if abs(b - a) > 2]
    assert jumps == []
    assert cells[-1] >= cells[0]


@pytest.mark.parametrize("cols, rows, w, h", [(150, 29, 1280, 800), (150, 27, 1366, 557),
                                              (126, 27, 1440, 900), (121, 27, 1680, 1050)])
def test_an_8x16_cell_that_fits_the_largest_share_is_never_refused(cols, rows, w, h):
    # the share times the width rounded below cols * 8 and fell to 9 pt
    assert cols * 8 <= w * 0.95 and rows * 16 <= h * 0.9
    assert dejavu(fit_font_size(cols, rows, w, h, dejavu)) >= (8, 16)


def test_a_common_monitor_gets_text_about_as_big_as_the_ultrawide_not_huge():
    size = fit_font_size(*CONTENT, 1920, 1080, dejavu)
    cw, ch = dejavu(size)
    assert 8 <= cw <= 10 and CONTENT[0] * cw <= 0.65 * 1920


def test_a_size_whose_cell_does_not_fit_is_never_picked_even_if_a_larger_one_does():
    # 13 pt (11 px) is wider than 15 pt (10 px): a width that takes 10 px cells but not 11
    size = fit_font_size(150, 10, round(150 * 10.5 / 0.45), 2000, dejavu)
    assert dejavu(size)[0] <= 10


def test_font_falls_back_to_the_minimum_when_nothing_fits():
    assert fit_font_size(500, 200, 800, 600, dejavu) == 6
