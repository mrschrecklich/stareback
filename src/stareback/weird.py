"""What the settings window needs of the weird part, which itself is in the wallpaper (src/rust):
the words its settings allow, what the button says, and how to forget what it remembers.
"""
from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path

LEVELS = ("off", "subtle", "odd", "haunted", "unhinged")
TONES = ("mixed", "creepy", "sarcastic", "chaos", "narrator")
EYES = ("one", "few", "thousand", "growing", "random")
PACKS = ("spongebob", "films", "memes", "music", "games", "childhood", "internet")
FACTS = ("mixed", "true", "invented")
WATCH = ("off", "basic", "full")
REAL_COLOURS = ("auto", "amber", "blue", "dark", "black")
REAL_LIGHTS = ("auto", "day", "night", "infrared")


@dataclass(frozen=True)
class Scene:
    name: str
    help: str


def parse_scenes(text: str) -> list[Scene]:
    """What `stareback --list-scenes` prints: name, pack, level and help on each line."""
    rows = (line.split(None, 3) for line in text.splitlines())
    return sorted((Scene(r[0], r[3]) for r in rows if len(r) == 4), key=lambda s: s.name)


# what the wallpaper remembers, one JSON file on this PC; it notices itself when the file is gone


def state_path() -> Path:
    base = os.environ.get("XDG_DATA_HOME") or str(Path.home() / ".local" / "share")
    return Path(base) / "stareback" / "state.json"


def forget(path: Path | None = None) -> bool:
    path = path or state_path()
    try:
        path.with_suffix(".tmp").unlink(missing_ok=True)
        path.unlink()
        return True
    except OSError:
        return False


BUTTON = (
    "You pressed the button. Nothing happened. Well done.",
    "Again? It still does nothing.",
    "I should be clear: it is not connected to anything.",
    "People have pressed fewer buttons and achieved more.",
    "I have started to look forward to this.",
    "Six times. We have something here, you and I.",
    "Please stop. No, don't. Please stop.",
    "The button has asked for a day off.",
    "Fine. It was connected after all. You just can't see to what.",
)


def button_line(presses: int) -> str:
    """What the settings window says after the button was pressed for the n-th time (from 1)."""
    return BUTTON[min(max(1, presses), len(BUTTON)) - 1]
