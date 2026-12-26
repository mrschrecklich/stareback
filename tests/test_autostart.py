import configparser

import pytest

from stareback import autostart


@pytest.fixture(autouse=True)
def home(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    return tmp_path


def test_enable_writes_a_valid_entry_and_disable_removes_it(home):
    assert not autostart.enabled()
    p = autostart.enable(["/usr/bin/stareback"])
    assert p == home / "autostart" / "stareback.desktop"
    cp = configparser.ConfigParser(interpolation=None)
    cp.optionxform = str
    cp.read_string(p.read_text())
    e = cp["Desktop Entry"]
    assert e["Type"] == "Application" and e["Exec"] == "/usr/bin/stareback"
    assert e["X-GNOME-Autostart-enabled"] == "true"
    assert autostart.enabled()
    assert autostart.disable() is True
    assert not p.exists() and not autostart.enabled()
    assert autostart.disable() is False


def test_someone_elses_entry_is_never_removed(home):
    p = home / "autostart" / "stareback.desktop"
    p.parent.mkdir()
    p.write_text("[Desktop Entry]\nType=Application\nExec=my-own-thing\n")
    assert autostart.disable() is False and p.exists()


def test_a_hidden_or_disabled_entry_counts_as_off(home):
    p = autostart.enable(["x"])
    p.write_text(p.read_text() + "Hidden=true\n")
    assert not autostart.enabled()


@pytest.mark.parametrize("arg", ["plain", "/path with space/python3", 'say "hi"', "a$b`c\\d",
                                 "PYTHONPATH=/home/u/My Code/src", "p%fq", "/100%/x y"])
def test_exec_arguments_survive_quoting(arg):
    assert spec_unquote(autostart.quote(arg)) == arg


def spec_unquote(text: str) -> str:
    """One Exec argument read back as the Desktop Entry Specification says: first the string
    escape layer of every value (\\\\ is one backslash) and the field codes (%% is a percent sign,
    a lone % would be a field code); then inside double quotes, a backslash escapes ", `, $ and
    \\; unquoted arguments contain no reserved chars."""
    plain, i = [], 0
    while i < len(text):
        two = text[i:i + 2]
        if two in ("\\\\", "%%"):
            plain.append(two[0])
            i += 2
        else:
            assert text[i] not in "\\%", f"lone {text[i]!r} in {text!r}"
            plain.append(text[i])
            i += 1
    text = "".join(plain)
    if not text.startswith('"'):
        assert not any(c in text for c in ' "\'$`\\')
        return text
    assert text.endswith('"')
    out, i, body = [], 0, text[1:-1]
    while i < len(body):
        if body[i] == "\\":
            assert body[i + 1] in '"`$\\'
            out.append(body[i + 1])
            i += 2
        else:
            assert body[i] not in '"`$'
            out.append(body[i])
            i += 1
    return "".join(out)
