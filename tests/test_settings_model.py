import pytest

from stareback import config
from stareback.display import Monitor
from stareback.settings_model import FOCUSABLE, PAGES, ROWS, STEPS, Model
from stareback.weird import Scene, parse_scenes

MONITORS = [Monitor("DP-2", 3440, 1440, 1440, 635, primary=True), Monitor("DP-4", 1440, 2560, 0, 0)]


def model(**values) -> Model:
    return Model(dict(config.defaults(), **values), monitors=list(MONITORS))


def focus(m: Model, name: str) -> int:
    m.focus = next(i for i, r in enumerate(ROWS) if r.name == name)
    return m.focus


def test_moving_skips_section_titles_and_wraps():
    m = model()
    seen = []
    for _ in range(len(FOCUSABLE)):
        seen.append(m.focus)
        m.move(+1)
    assert seen == list(FOCUSABLE) and m.focus == FOCUSABLE[0]
    m.move(-1)
    assert m.focus == FOCUSABLE[-1]


def test_steps_move_through_their_list_and_stop_at_the_ends():
    m = model(period=60.0)
    focus(m, "period")
    m.change(+1)
    assert m.values["period"] == 90.0
    for _ in range(30):
        m.change(+1)
    assert m.values["period"] == STEPS["period"][-1]
    m2 = model(period=61.0)                          # a hand-written value: the next step that way
    focus(m2, "period")
    m2.change(-1)
    assert m2.values["period"] == 60.0
    m2.values["period"] = 61.0
    m2.change(+1)
    assert m2.values["period"] == 90.0


@pytest.mark.parametrize("start, step, end", [(40, +1, 40), (40, -1, 32), (7, +1, 8), (7, -1, 7),
                                              (8, -1, "auto"), ("auto", +1, 8)])
def test_a_font_size_outside_the_list_moves_the_way_pressed(start, step, end):
    # Right from 7 or 40 (the file allows 6-72) jumped to auto
    m = model(font_size=start)
    focus(m, "font_size")
    m.change(step)
    assert m.values["font_size"] == end


def test_monitor_cycles_primary_then_each_connected_one():
    m = model()
    focus(m, "monitor")
    got = []
    for _ in range(3):
        m.change(+1)
        got.append(m.values["monitor"])
    assert got == ["DP-2", "DP-4", "primary"]
    assert model(monitor="HDMI-9").monitor_choices()[-1] == "HDMI-9"   # kept, shown as missing


def test_views_toggle_but_one_always_stays_on():
    m = model(views=("card",))
    i = focus(m, "views")
    m.toggle(i, view=0)
    assert m.values["views"] == ("card",) and "stays on" in m.message
    m.toggle(i, view=2)
    m.toggle(i, view=1)
    assert m.values["views"] == ("card", "hardware", "stats")      # always in the fixed order


def test_toggle_rows_and_buttons_return_actions_for_the_window():
    m = model()
    assert m.toggle(focus(m, "autostart")) == "autostart"
    i = focus(m, "running")
    assert m.change(+1, i) == "start" and m.change(-1, i) == "stop"


def test_typed_values_are_checked():
    m = model()
    focus(m, "bg")
    assert m.editable() and m.edit_text() == "#0b0e14"
    assert "expected #rrggbb" in m.set_text("navy")
    assert m.values["bg"] == "#0b0e14"
    assert m.set_text("#102030") is None and m.values["bg"] == "#102030"
    focus(m, "accent")
    assert m.set_text("") is None and m.values["accent"] == ""         # back to the distro's


def test_dirty_until_marked_saved_and_apply_lights_up():
    m = model()
    assert not m.dirty
    focus(m, "eye")
    m.change(+1)
    assert m.dirty and m.values["eye"] is False
    apply = next(s for s in m.lines()[-2] if s.hit == (-1, "apply"))
    assert apply.role == "button"
    m.mark_saved()
    assert not m.dirty
    assert next(s for s in m.lines()[-2] if s.hit == (-1, "apply")).role == "dim"


def test_every_line_fits_the_window_and_clicks_land_on_their_row():
    from stareback.settings_model import WIDTH
    m = model(accent="#ff8800", font_size=12)
    m.status.update(running=4242, autostart=True, found="/usr/bin/fastfetch 2.66.0",
                    session="Wayland: needs an X11 session")
    m.scenes = [Scene("letter-of-the-day", "x" * 200)]
    m.values.update(structure="title:" * 40, fastfetch="/x" * 60)
    hits = set()
    for page in range(len(PAGES)):
        m.turn_page(page)
        for line in m.lines():
            for seg in line:
                assert seg.col + len(seg.text) <= WIDTH, seg
        hits |= {s.hit for line in m.lines() for s in line if s.hit}
    for i in FOCUSABLE:
        assert any(h[0] == i for h in hits), ROWS[i].label         # every row can be clicked


@pytest.mark.parametrize("name", ["monitor", "font_size", "bg", "accent", "eye"])
def test_left_then_right_comes_back(name):
    m = model()
    focus(m, name)
    before = m.values[name]
    m.change(+1)
    m.change(-1)
    assert m.values[name] == before


def test_every_setting_of_the_file_is_in_the_window():
    assert {f.name for f in config.FIELDS} <= {r.name for r in ROWS}


def test_the_words_to_pick_from_can_all_be_picked():
    m = model()
    for r in [r for r in ROWS if r.kind in ("pick", "switch")]:
        focus(m, r.name)
        before = m.values[r.name]
        m.change(+1)
        assert m.values[r.name] != before, r.name
        config.parse_value(config.BY_NAME[r.name], config.format_value(config.BY_NAME[r.name], m.values[r.name]))


def test_packs_switch_one_by_one_down_to_none():
    m = model()
    rows = [i for i, r in enumerate(ROWS) if r.name == "packs"]
    m.toggle(rows[1], view=0)
    assert "games" not in m.values["packs"] and len(m.values["packs"]) == 6
    m.toggle(rows[1], view=0)
    assert m.values["packs"] == config.BY_NAME["packs"].options          # back in the fixed order
    for i in rows:
        for k in range(len(ROWS[i].options)):
            m.toggle(i, view=k)
    assert m.values["packs"] == () and config.format_value(config.BY_NAME["packs"], ()) == "none"


def test_turning_the_weirdness_down_gets_an_answer_and_the_button_does_nothing():
    m = model(weirdness="haunted")
    focus(m, "weirdness")
    m.change(-1)
    assert m.values["weirdness"] == "odd" and m.message == "oh. ok."
    focus(m, "button")
    before = dict(m.values)
    said = []
    for _ in range(12):
        assert m.toggle() is None
        said.append(m.message)
    assert m.values == before and len(set(said)) == 9 and said[-1] == said[-2]


def test_what_watch_does_is_said_beside_it():
    m = model()
    focus(m, "watch")
    seen = []
    for _ in range(3):
        seen.append(m.lines()[-3][0].text)
        m.change(+1)
    assert "nothing" in seen[0] and "never which" in seen[1] and "websites" in seen[2]


def test_a_thousand_eyes_are_called_many_but_keep_their_name_in_the_file():
    m = model(eyes="few")
    i = focus(m, "eyes")
    m.change(+1)
    assert m.values["eyes"] == "thousand"
    row = ROWS[i]
    assert [s.text for s in m.value_text(row)] == ["<", "many", ">"]
    m.change(+1)
    assert m.values["eyes"] == "growing" and m.value_text(row)[1].text == "growing"
    m.change(+1)
    assert m.values["eyes"] == "random"


def shown(m: Model, name: str) -> str:
    return " ".join(s.text for s in m.value_text(next(r for r in ROWS if r.name == name)))


def test_what_fastfetch_is_asked_can_be_typed_and_goes_back_to_auto():
    m = model()
    for name, text in (("fastfetch", "/opt/fastfetch"), ("logo", "arch"), ("structure", "title:os:cpu")):
        focus(m, name)
        assert m.editable() and shown(m, name) == "auto" and m.edit_text() == ""
        assert m.set_text(text) is None and m.values[name] == text and shown(m, name) == text
        for back in ("auto", ""):
            m.set_text(text)
            assert m.set_text(back) is None and m.values[name] == "" and shown(m, name) == "auto"


SCENES = [Scene("angel", "be not afraid"), Scene("dvd", "a logo"), Scene("real-birth", "it loses")]


def test_a_scene_is_picked_by_arrows_or_by_name_and_played_until_stop():
    m = model()
    i = focus(m, "scene")
    assert m.change(+1) is None and shown(m, "scene").startswith("none")    # not listed yet
    m.scenes = list(SCENES)
    m.change(-1)
    assert m.scene_name() == "real-birth" and "3 of 3" in shown(m, "scene")
    assert m.lines()[-3][0].text == "it loses"
    assert m.set_text("DV") is None and m.scene_name() == "dvd"
    assert m.set_text("birth") is None and m.scene_name() == "real-birth"
    assert "no scene" in m.set_text("nope") and m.scene_name() == "real-birth"
    assert m.toggle() == "play"
    m.playing = "real-birth"
    assert m.toggle() == "end"
    m.change(+1)
    assert m.toggle(i) == "play"                        # another one: it takes the place of the first
    assert not m.dirty                                  # none of this is a setting


def test_the_program_s_list_of_scenes_is_read():
    text = "angel                -          haunted   a biblically accurate angel. be not afraid\n" \
           "acrostic             music      odd       read the first letters\n\nnonsense\n"
    assert parse_scenes(text) == [Scene("acrostic", "read the first letters"),
                                  Scene("angel", "a biblically accurate angel. be not afraid")]


def test_no_explanation_is_cut_off():
    from stareback.settings_model import WATCH_HELP, WIDTH
    texts = [r.help for r in ROWS if r.help] + list(WATCH_HELP.values())
    assert [t for t in texts if len(t) > WIDTH - 2] == []
