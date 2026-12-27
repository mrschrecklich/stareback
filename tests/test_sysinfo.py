from pathlib import Path

from stareback import sysinfo

FIX = Path(__file__).parent / "fixtures"


def test_parse_info_reads_title_and_key_value_lines_in_order():
    title, lines = sysinfo.parse_info((FIX / "ff-info-pipe.txt").read_text())
    assert title == "nora@nora-PC"
    assert lines[0] == ("OS", "Ubuntu 22.04.5 LTS (Jammy Jellyfish) x86_64")
    assert ("CPU", "AMD Ryzen 7 1234 (12) @ 4.30 GHz") in lines
    # a key that itself carries a parenthesis stays one key
    assert ("Display (MON1234)", '2560x1440 in 27", 165 Hz [External] *') in lines
    assert lines[-1] == ("Locale", "en_US.UTF-8")
    # separator and the colour-block rows are not info lines
    assert all(set(k) != {"-"} and "\x1b" not in k + v for k, v in lines)


def test_parse_ansi_ubuntu_logo_is_bold_red_and_keeps_spacing():
    rows = sysinfo.parse_ansi((FIX / "ff-logo-ubuntu.ansi").read_text())
    assert len(rows) == 20
    assert "".join(t for t, _ in rows[0]) == " " * 29 + "...."
    colours = {c for r in rows for t, c in r if t.strip()}
    assert colours == {sysinfo.BRIGHT[1]}          # \e[1m\e[31m -> bright red
    assert sysinfo.dominant_colour(rows) == sysinfo.BRIGHT[1]


def test_parse_ansi_colours_reset_256_and_truecolor():
    text = "\x1b[34mab\x1b[1mcd\x1b[0mef\n\x1b[38;5;196mX\x1b[38;2;1;2;3mY\x1b[39mZ\n\n"
    rows = sysinfo.parse_ansi(text)
    assert rows[0] == [("ab", sysinfo.BASE[4]), ("cd", sysinfo.BRIGHT[4]), ("ef", sysinfo.DEFAULT_FG)]
    assert rows[1] == [("X", "#ff0000"), ("Y", "#010203"), ("Z", sysinfo.DEFAULT_FG)]
    assert len(rows) == 2                           # trailing blank rows dropped


def test_colour_state_carries_across_lines():
    rows = sysinfo.parse_ansi("\x1b[32mgreen\nstill\x1b[m")
    assert rows[1] == [("still", sysinfo.BASE[2])]


def test_fastfetch_runs_under_the_login_shell_without_exec():
    cmd = sysinfo.shell_command("/opt/ff dir/fastfetch", ["-s", "os:cpu"], shell="/bin/bash")
    assert cmd == ["/bin/bash", "-c", "'/opt/ff dir/fastfetch' -s os:cpu; true"]


def test_os_release_parser():
    osr = sysinfo.parse_os_release('NAME="Ubuntu"\nPRETTY_NAME="Ubuntu 22.04.5 LTS"\nID=ubuntu\n')
    assert osr["PRETTY_NAME"] == "Ubuntu 22.04.5 LTS" and osr["ID"] == "ubuntu"


def test_collect_falls_back_when_fastfetch_is_missing(tmp_path):
    info = sysinfo.collect(str(tmp_path / "no-such-fastfetch"))
    assert info.source == "fallback"
    assert info.lines[0][0] == "OS" and info.logo


# --- the real fastfetch path, driven by a fake fastfetch ----------------------

import os
import stat
import subprocess
import time

import pytest


def fake_fastfetch(tmp_path, body: str) -> str:
    """An executable `fastfetch` stand-in; `body` is POSIX sh."""
    path = tmp_path / "fastfetch"
    path.write_text("#!/bin/sh\n" + body)
    path.chmod(path.stat().st_mode | stat.S_IXUSR)
    return str(path)


def printing_fastfetch(tmp_path, info: str = "ff-info-pipe.txt") -> str:
    return fake_fastfetch(tmp_path, f"""
case " $* " in
  *" -s none "*) cat '{FIX / "ff-logo-ubuntu.ansi"}' ;;
  *" -s "*) printf 'nora@box\\n--------\\nOS: Ubuntu\\nTerminal: kitty\\n' ;;
  *) cat '{FIX / info}' ;;
esac
""")


def test_fastfetch_path_drops_terminal_lines_by_default(tmp_path, monkeypatch):
    monkeypatch.setenv("SHELL", "/bin/sh")
    info = sysinfo.collect(printing_fastfetch(tmp_path))
    assert info.source == "fastfetch"
    keys = [k for k, _ in info.lines]
    assert "OS" in keys and "Terminal" not in keys and "Terminal Font" not in keys
    assert info.accent == sysinfo.BRIGHT[1]
    assert len(info.logo) == 20


def test_fastfetch_path_keeps_terminal_when_structure_asks_for_it(tmp_path, monkeypatch):
    monkeypatch.setenv("SHELL", "/bin/sh")
    info = sysinfo.collect(printing_fastfetch(tmp_path), structure="title:separator:os:terminal")
    assert info.lines == [("OS", "Ubuntu"), ("Terminal", "kitty")]


def test_fastfetch_printing_nothing_falls_back(tmp_path, monkeypatch):
    monkeypatch.setenv("SHELL", "/bin/sh")
    assert sysinfo.collect(fake_fastfetch(tmp_path, "exit 0\n")).source == "fallback"


def _gone(pid: int) -> bool:
    try:
        state = open(f"/proc/{pid}/stat").read().split(")")[-1].split()[0]
    except (FileNotFoundError, ProcessLookupError):   # gone, or going while we read
        return True
    return state == "Z"            # killed, waiting for its new parent to reap it


def test_the_home_folder_may_be_written_as_a_tilde(tmp_path, monkeypatch):
    monkeypatch.setenv("HOME", str(tmp_path))
    program = tmp_path / "bin" / "fastfetch"
    program.parent.mkdir()
    program.write_text("#!/bin/sh\n")
    assert sysinfo.find_fastfetch("~/bin/fastfetch") is None      # not executable yet
    program.chmod(0o755)
    assert sysinfo.find_fastfetch("~/bin/fastfetch") == str(program)
    assert sysinfo.find_fastfetch("~nobody/bin/fastfetch") is None


def test_a_hanging_fastfetch_is_killed_with_its_shell(tmp_path, monkeypatch):
    monkeypatch.setenv("SHELL", "/bin/sh")
    pidfile = tmp_path / "pid"
    ff = fake_fastfetch(tmp_path, f"echo $$ > '{pidfile}'\nexec sleep 30\n")
    with pytest.raises(subprocess.SubprocessError):
        sysinfo.from_fastfetch(ff, timeout=0.5)
    pid = int(pidfile.read_text())
    deadline = time.monotonic() + 3
    while not _gone(pid) and time.monotonic() < deadline:
        time.sleep(0.05)
    assert _gone(pid), "fastfetch outlived its timeout"
