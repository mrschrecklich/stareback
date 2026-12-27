import pytest

from stareback import config


def test_no_file_gives_the_defaults_and_no_warning(tmp_path):
    values, warnings = config.load(tmp_path / "none.ini")
    assert values == config.defaults() and warnings == []
    assert values["monitor"] == "primary" and values["font_size"] == "auto"


def test_save_then_load_round_trips_every_field(tmp_path):
    path = tmp_path / "sub" / "config.ini"
    want = dict(config.defaults(), monitor="DP-4", views=("stats", "card"), period=30.0,
                eye=False, font_size=12, bg="#101010", accent="#ff8800", eye_fps=10.0,
                structure="title:separator:os")
    config.save(want, path)
    got, warnings = config.load(path)
    assert got == want and warnings == []
    assert "# seconds per view" in path.read_text()        # the file documents itself


def test_bad_lines_are_ignored_one_warning_each_and_the_rest_is_used(tmp_path):
    path = tmp_path / "config.ini"
    path.write_text("[stareback]\nperiod = -3\nbg = red\nviews = card,nope\n"
                    "colour = blue\nfps = 15\neye = maybe\n")
    values, warnings = config.load(path)
    assert values["fps"] == 15.0
    assert values["period"] == 60.0 and values["bg"] == "#0b0e14" and values["eye"] is True
    assert len(warnings) == 5 and any("unknown setting 'colour'" in w for w in warnings)


def test_a_stray_line_or_a_repeated_key_keeps_every_valid_setting(tmp_path):
    # one malformed line made the whole file read as the defaults, and Apply in the
    # settings window then overwrote the user's settings with them
    path = tmp_path / "config.ini"
    path.write_text("[stareback]\nmonitor = DP-4\nfps = 15\njust some words\nperiod = 30\n"
                    "fps = 12\n")
    values, warnings = config.load(path)
    assert values["monitor"] == "DP-4" and values["period"] == 30.0 and values["fps"] == 12.0
    assert warnings == [f"{path}: line 4 ignored: 'just some words'"]


@pytest.mark.parametrize("above", ["oops\n", "fps = 3\n", "# a note\noops\n"])
def test_a_line_above_the_section_is_one_warning_not_the_whole_file(tmp_path, above):
    # configparser stopped at it and every setting was lost
    path = tmp_path / "config.ini"
    path.write_text(above + "[stareback]\nmonitor = DP-4\nfps = 12\n")
    values, warnings = config.load(path)
    assert values["monitor"] == "DP-4" and values["fps"] == 12.0
    assert len(warnings) == 1 and ("oops" in warnings[0] or "'fps' is above" in warnings[0])
    if "oops" in above:
        assert f"line {above.count(chr(10))}" in warnings[0]


def test_an_empty_file_is_no_warning(tmp_path):
    path = tmp_path / "config.ini"
    path.write_text("\n")
    assert config.load(path) == (config.defaults(), [])


@pytest.mark.parametrize("text", ["not ini at all\n", "[other]\nfps = 3\n", b"\xff\xfe".decode("latin-1")])
def test_an_unusable_file_gives_the_defaults_and_one_warning(tmp_path, text):
    path = tmp_path / "config.ini"
    path.write_text(text)
    values, warnings = config.load(path)
    assert values == config.defaults() and len(warnings) == 1


@pytest.mark.parametrize("name, text, value", [
    ("font_size", "AUTO", "auto"), ("font_size", "18", 18), ("eye", "On", True),
    ("accent", "", ""), ("views", " hardware , stats ", ("hardware", "stats")),
    ("bg", "#ABCDEF", "#abcdef"), ("period", "5", 5.0)])
def test_values_are_parsed(name, text, value):
    assert config.parse_value(config.BY_NAME[name], text) == value


@pytest.mark.parametrize("name, text", [
    ("font_size", "5"), ("font_size", "big"), ("period", "4"), ("fps", "nan"), ("bg", ""),
    ("views", ""), ("monitor", "")])
def test_out_of_range_values_are_refused(name, text):
    with pytest.raises(ValueError):
        config.parse_value(config.BY_NAME[name], text)


def test_the_wallpaper_knows_the_same_settings_and_words():
    # two tables, one in each language: here they are compared
    from pathlib import Path
    import re
    rust = Path(__file__).resolve().parent.parent / "src" / "rust" / "src"
    table = (rust / "config.rs").read_text().split("pub const FIELDS")[1].split("];")[0]
    assert re.findall(r'^    \("(\w+)", Kind::', table, re.M) == [f.name for f in config.FIELDS]
    words = (rust / "weird" / "mod.rs").read_text()
    for name, const in re.findall(r'\("(\w+)", Kind::(?:Choice|Flags)\((\w+)\)', table):
        listed = re.search(rf"const {const}: [^=]*= &?\[(.*?)\];", words, re.S).group(1)
        assert tuple(re.findall(r'"(\w+)"', listed)) == config.BY_NAME[name].options, name


def test_a_file_from_before_a_setting_was_added_goes_on_working(tmp_path):
    p = tmp_path / "config.ini"
    p.write_text("[stareback]\nperiod = 30\nreal_eyes = no\n")
    assert config.load(p) == (dict(config.defaults(), period=30.0, real_eyes=False), [])
    p.write_text("[stareback]\nlanguage = german\n")          # there was one until 0.4.0
    assert config.load(p) == (config.defaults(), [])
    p.write_text("[stareback]\nreal_colour = green\n")
    values, warnings = config.load(p)
    assert values["real_colour"] == "auto" and len(warnings) == 1


def test_what_flickers_or_counts_is_off_until_switched_on(tmp_path):
    # as the README promises; the window writes every setting, so its own defaults count too. Also in config.rs
    config.save(config.defaults(), tmp_path / "config.ini")
    for values in (config.defaults(), config.load(tmp_path / "config.ini")[0]):
        assert (values["weirdness"], values["watch"], values["eyes"]) == ("off", "off", "one")
        assert "you" not in values["views"]


def test_saving_keeps_who_may_read_the_file(tmp_path):
    p = tmp_path / "config.ini"
    config.save(config.defaults(), p)
    new = p.stat().st_mode & 0o777
    (tmp_path / "other").touch()
    assert new == (tmp_path / "other").stat().st_mode & 0o777    # as the umask says
    for mode in (0o600, 0o640, 0o664):
        p.chmod(mode)
        config.save(config.defaults(), p)
        assert p.stat().st_mode & 0o777 == mode


def test_only_a_line_feed_breaks_a_line_as_in_the_wallpaper(tmp_path):
    # str.splitlines knows these too; config.rs has the same test
    p = tmp_path / "config.ini"
    for odd in "\r\v\f\x85\u2028\u2029":
        text = f"a{odd}b"
        assert config.parse_value(config.BY_NAME["never_mention"], text) == text
        p.write_bytes(f"[stareback]\r\nnever_mention = {text}\r\n  c\r\nfps = 30\r\n".encode())
        values, warnings = config.load(p)
        assert (values["never_mention"], values["fps"], warnings) == (f"{text},c", 30.0, [])
        assert config.load(config.save(values, p)) == (values, [])


def test_line_breaks_never_make_other_settings(tmp_path):
    # pasted into the window's field, or a list written over several lines
    nasty = "keepassxc\n signal\r\n\nweirdness = unhinged\nwatch = full\n"
    p = tmp_path / "config.ini"
    for f in [f for f in config.FIELDS if f.kind == "text"]:
        values = dict(config.defaults(), **{f.name: config.parse_value(f, nasty)})
        assert "\n" not in values[f.name] and "\r" not in values[f.name]
        assert config.load(config.save(values, p)) == (values, []), f.name
    assert config.parse_value(config.BY_NAME["never_mention"], "a\nb\n") == "a,b"
    p.write_text("[stareback]\nnever_mention = a\n  b\n")
    assert config.load(p)[0]["never_mention"] == "a,b"
