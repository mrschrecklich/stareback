"""The settings file, `$XDG_CONFIG_HOME/stareback/config.ini`: all that the settings window and
the wallpaper (src/rust/src/config.rs, the same table) have in common. One table of fields says
each setting's type, default and limits; the file and the window check values with `parse_value`.

INI rather than TOML: Python 3.10 (Ubuntu 22.04's) has no TOML reader, and the package depends
on nothing but the standard library.
"""
from __future__ import annotations

import ast
import configparser
import math
import os
import re
import stat
from dataclasses import dataclass
from pathlib import Path

from .weird import EYES, FACTS, LEVELS, PACKS, REAL_COLOURS, REAL_LIGHTS, TONES, WATCH

DEFAULT_VIEWS = ("card", "hardware", "stats")
VIEWS = (*DEFAULT_VIEWS, "you")
HEX_RE = re.compile(r"^#[0-9a-f]{6}$")
SECTION = "stareback"
TOP = "~top~"                       # lines above any section, see load()


@dataclass(frozen=True)
class Field:
    name: str
    kind: str                  # bool, number, text, colour, views, font_size, choice, flags
    default: object
    help: str
    low: float = 0.0
    high: float = math.inf
    optional: bool = False     # text/colour: empty means "automatic"
    options: tuple = ()        # choice, flags: the words allowed


FIELDS = (
    Field("monitor", "text", "primary", "monitor name from xrandr, or primary"),
    Field("views", "views", DEFAULT_VIEWS, "views to rotate through"),
    Field("period", "number", 60.0, "seconds per view", 5, 3600),
    Field("eye", "bool", True, "the eye instead of the distro logo"),
    Field("font", "text", "DejaVu Sans Mono", "monospace font family"),
    Field("font_size", "font_size", "auto", "points, or auto to fit the monitor", 6, 72),
    Field("bg", "colour", "#0b0e14", "background colour"),
    Field("accent", "colour", "", "accent colour (empty: the distro's)", optional=True),
    Field("fps", "number", 30.0, "frame rate while text scrambles", 1, 60),
    Field("eye_fps", "number", 20.0, "frame rate while the eye moves", 1, 60),
    Field("info_refresh", "number", 600.0, "seconds between fastfetch runs", 30, 86400),
    Field("fastfetch", "text", "", "path to fastfetch (empty: from PATH)", optional=True),
    Field("logo", "text", "", "fastfetch logo name (empty: your distro)", optional=True),
    Field("structure", "text", "", "fastfetch modules, e.g. title:separator:os:cpu", optional=True),
    # the weird part (stareback.weird); as set here it does nothing
    Field("weirdness", "choice", "off", "how often odd things happen: " + ", ".join(LEVELS), options=LEVELS),
    Field("tone", "choice", "mixed", "their flavour: " + ", ".join(TONES), options=TONES),
    Field("eyes", "choice", "one", "how many eyes: " + ", ".join(EYES), options=EYES),
    Field("moods", "bool", True, "the eye may have moods"),
    Field("glitches", "bool", True, "glitches may happen"),
    Field("real_eyes", "bool", True, "the eye may turn real for a while"),
    Field("real_colour", "choice", "auto", "the real eye's colour: " + ", ".join(REAL_COLOURS), options=REAL_COLOURS),
    Field("real_light", "choice", "auto", "the light on it (auto: by the time of day): " + ", ".join(REAL_LIGHTS), options=REAL_LIGHTS),
    Field("messages", "bool", True, "messages may appear"),
    Field("packs", "flags", PACKS, "references allowed: " + ",".join(PACKS) + " (or none)", options=PACKS),
    Field("facts", "choice", "mixed", "facts about you: " + ", ".join(FACTS), options=FACTS),
    Field("watch", "choice", "off", "count keys and clicks and see which program is in front (basic), "
          "and the website or file in its title too (full)", options=WATCH),
    Field("never_mention", "text", "keepassxc,bitwarden,1password", "programs and words Watch ignores, "
          "with commas between", optional=True),
)
GONE = ("language",)                   # settings there were once: read without a word
BY_NAME = {f.name: f for f in FIELDS}


def default_path() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(base) / "stareback" / "config.ini"


def defaults() -> dict:
    return {f.name: f.default for f in FIELDS}


def parse_value(field: Field, text: str):
    """The value of `field` written as `text`; ValueError with a short reason if it is not one."""
    text = text.strip()
    if field.kind == "bool":
        low = text.lower()
        if low in ("1", "yes", "true", "on"):
            return True
        if low in ("0", "no", "false", "off"):
            return False
        raise ValueError("expected yes or no")
    if field.kind == "number":
        v = float(text)
        if not (math.isfinite(v) and field.low <= v <= field.high):
            raise ValueError(f"expected {field.low:g} to {field.high:g}")
        return v
    if field.kind == "font_size":
        if text.lower() == "auto":
            return "auto"
        v = int(text)
        if not field.low <= v <= field.high:
            raise ValueError(f"expected auto or {field.low:g} to {field.high:g}")
        return v
    if field.kind == "colour":
        low = text.lower()
        if low == "" and field.optional:
            return ""
        if not HEX_RE.match(low):
            raise ValueError("expected #rrggbb")
        return low
    if field.kind == "views":
        names = tuple(n.strip() for n in text.split(",") if n.strip())
        bad = [n for n in names if n not in VIEWS]
        if bad or not names:
            raise ValueError(f"expected a list of {', '.join(VIEWS)}")
        return names
    if field.kind == "choice":
        low = text.lower()
        if low not in field.options:
            raise ValueError(f"expected {', '.join(field.options)}")
        return low
    if field.kind == "flags":
        names = [n.strip().lower() for n in text.split(",") if n.strip()]
        if names == ["none"]:
            return ()
        if not names or any(n not in field.options for n in names):
            raise ValueError(f"expected none or a list of {', '.join(field.options)}")
        return tuple(n for n in field.options if n in names)
    # one line in the file: what came after a line break would be read as other settings
    # (only at \n, as the wallpaper splits it: str.splitlines knows eight more line breaks)
    text = ("," if field.name == "never_mention" else " ").join(t.strip() for t in text.split("\n") if t.strip())
    if not text and not field.optional:
        raise ValueError("must not be empty")
    return text


def format_value(field: Field, value) -> str:
    if field.kind == "bool":
        return "yes" if value else "no"
    if field.kind == "number":
        return f"{value:g}"
    if field.kind == "views":
        return ",".join(value)
    if field.kind == "flags":
        return ",".join(value) or "none"
    return str(value)


def load(path: Path | None = None) -> tuple[dict, list[str]]:
    """Settings from the file over the defaults, and a warning for each line that was not used.
    A missing file is no warning; an unreadable one gives the defaults and one warning."""
    path = path or default_path()
    values, warnings = defaults(), []
    # strict=False: a duplicated key keeps its last value instead of failing the whole file
    cp = configparser.ConfigParser(interpolation=None, strict=False)
    try:
        text = path.read_bytes().decode("utf-8")    # not read_text: it takes a lone \r for a line break
    except FileNotFoundError:
        return values, warnings
    except (OSError, UnicodeDecodeError) as e:
        return values, [f"{path}: unreadable, using defaults ({e.__class__.__name__})"]
    try:
        # a section of our own above the first line, so a stray line before [stareback]
        # is one bad line, not the whole file; its line numbers are one more
        cp.read_string(f"[{TOP}]\n" + text)
    except configparser.ParsingError as e:
        # raised only after every line was read: the valid ones are in `cp` already
        warnings += [f"{path}: line {n - 1} ignored: {ast.literal_eval(line).strip()!r}"
                     for n, line in e.errors]
    except configparser.Error as e:
        return values, [f"{path}: unreadable, using defaults ({e.__class__.__name__})"]
    for key in cp[TOP] if cp.has_section(TOP) else ():
        warnings.append(f"{path}: {key!r} is above [{SECTION}], ignored")
    if not cp.has_section(SECTION):
        # an empty file is no mistake; otherwise one warning says it all
        return values, [f"{path}: no [{SECTION}] section, using defaults"] if text.strip() else []
    for key, text in cp.items(SECTION, raw=True):
        field = BY_NAME.get(key.replace("-", "_"))
        if key.replace("-", "_") in GONE:
            continue                   # from an older version: no mistake
        if field is None:
            warnings.append(f"{path}: unknown setting {key!r} ignored")
            continue
        try:
            values[field.name] = parse_value(field, text)
        except ValueError as e:
            warnings.append(f"{path}: {key} = {text!r} ignored: {e}")
    return values, warnings


def save(values: dict, path: Path | None = None, mode: int | None = None) -> Path:
    """Write every setting (defaults included, so the file documents itself); atomic replace.
    `mode`: who may read it. None: whoever could before; a new file as the umask says."""
    path = path or default_path()
    if mode is None:
        try:
            mode = stat.S_IMODE(path.stat().st_mode)
        except FileNotFoundError:
            pass
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = ["# stareback settings. Command-line flags override these.", f"[{SECTION}]"]
    for f in FIELDS:
        lines.append(f"# {f.help}")
        lines.append(f"{f.name} = {format_value(f, values.get(f.name, f.default))}")
    tmp = path.with_suffix(".ini.tmp")
    tmp.unlink(missing_ok=True)
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o666 if mode is None else 0o600)
    with open(fd, "w", encoding="utf-8") as f:
        if mode is not None:
            os.fchmod(fd, mode)
        f.write("\n".join(lines) + "\n")
    os.replace(tmp, path)
    return path
