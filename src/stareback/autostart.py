"""Launch at login through an XDG autostart entry, `~/.config/autostart/stareback.desktop`,
which GNOME, KDE Plasma, XFCE, Cinnamon, MATE and LXQt all read. Turning it off removes the
entry, but only one this program wrote (it carries a marker line)."""
from __future__ import annotations

import os
import shutil
from pathlib import Path

MARKER = "X-stareback-Autostart=true"


def path() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(base) / "autostart" / "stareback.desktop"


def quote(arg: str) -> str:
    """One argument of a desktop entry's Exec line (Desktop Entry Specification, "Exec key"):
    quoted if it has a reserved character, with ", `, $ and \\ escaped inside the quotes; then,
    as every value of the file, \\ doubled (the string escape layer, read first) and % doubled
    (a lone % starts a field code such as %f: `p%fq` was launched as `pq`)."""
    if arg and not any(c in arg for c in ' \t\n"\'\\><~|&;$*?#()`'):
        quoted = arg
    else:
        quoted = '"' + "".join("\\" + c if c in '"`$\\' else c for c in arg) + '"'
    return quoted.replace("\\", "\\\\").replace("%", "%%")


def command() -> list[str]:
    """How to start the background: where it is on PATH, else where the package puts it."""
    return [shutil.which("stareback") or "/usr/bin/stareback"]


def entry(cmd: list[str]) -> str:
    return "\n".join([
        "[Desktop Entry]",
        "Type=Application",
        "Name=stareback",
        "Comment=fastfetch's system info as an animated desktop background",
        "Exec=" + " ".join(quote(a) for a in cmd),
        "Icon=stareback",
        "Terminal=false",
        "X-GNOME-Autostart-enabled=true",
        "X-GNOME-Autostart-Delay=5",     # after the desktop and its icons are up
        MARKER,
        "",
    ])


def enabled(p: Path | None = None) -> bool:
    p = p or path()
    try:
        text = p.read_text(encoding="utf-8")
    except OSError:
        return False
    lines = {ln.strip() for ln in text.splitlines()}
    return "Hidden=true" not in lines and "X-GNOME-Autostart-enabled=false" not in lines


def enable(cmd: list[str] | None = None, p: Path | None = None) -> Path:
    p = p or path()
    p.parent.mkdir(parents=True, exist_ok=True)
    tmp = p.with_suffix(".desktop.tmp")
    tmp.write_text(entry(cmd or command()), encoding="utf-8")
    os.replace(tmp, p)
    return p


def disable(p: Path | None = None) -> bool:
    """Remove our entry. False (and nothing removed) if there is none or someone else wrote it."""
    p = p or path()
    try:
        text = p.read_text(encoding="utf-8")
    except OSError:
        return False
    if MARKER not in text.splitlines():
        return False
    p.unlink()
    return True
