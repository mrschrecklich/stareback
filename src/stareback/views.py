"""The three views the morph rotates between: fastfetch card, hardware, live stats.

Each view is a panel (rows of `(column offset, text, colour)`) drawn right of the distro logo.
`Layout` puts the logo at the same place for every view, so only the panel morphs, and centres
the whole frame on the screen using the largest panel. Nothing here reads a clock or /proc.
"""
from __future__ import annotations

import re
from dataclasses import dataclass
from datetime import datetime

from . import livestats
from .morph import Grid
from .sysinfo import BASE, BRIGHT, DEFAULT_FG, Info

Piece = tuple  # (dx, text, colour) or (dx, text, colour, True) for cells that change instantly
Panel = list[list[Piece]]

GAP = 3
FG = DEFAULT_FG
DIM = "#3a3f4b"
BAR_WIDTH = 30
SPARK_WIDTH = 60                       # one sample a second: the last minute

VIEWS = ("card", "hardware", "stats", "you")
HARDWARE_KEYS = ("Host", "CPU", "GPU", "Memory", "Swap", "Disk", "Display", "Battery")
PERCENT_RE = re.compile(r"\((\d+(?:\.\d+)?)%\)")


def percent(value: str) -> float | None:
    """The first `(NN%)` fastfetch prints in a value, as a fraction."""
    m = PERCENT_RE.search(value)
    return float(m.group(1)) / 100 if m else None


def bar_pieces(dx: int, fraction: float, width: int, color: str) -> list[Piece]:
    filled = round(max(0.0, min(1.0, fraction)) * width)
    out = []
    if filled:
        out.append((dx, "█" * filled, color, True))
    if width - filled:
        out.append((dx + filled, "░" * (width - filled), DIM, True))
    return out


# --- block digits for the clock: 3x5 pixels, each pixel two cells wide -----------------------

DIGITS = {
    "0": ("###", "# #", "# #", "# #", "###"), "1": (" # ", "## ", " # ", " # ", "###"),
    "2": ("###", "  #", "###", "#  ", "###"), "3": ("###", "  #", "###", "  #", "###"),
    "4": ("# #", "# #", "###", "  #", "  #"), "5": ("###", "#  ", "###", "  #", "###"),
    "6": ("###", "#  ", "###", "# #", "###"), "7": ("###", "  #", "  #", "  #", "  #"),
    "8": ("###", "# #", "###", "# #", "###"), "9": ("###", "# #", "###", "  #", "###"),
    ":": (" ", "#", " ", "#", " "),
}


def big_text(text: str, spacing: int = 2) -> list[str]:
    """`text` (digits and colons) as five rows of block characters."""
    rows = [""] * 5
    for i, ch in enumerate(text):
        glyph = DIGITS[ch]
        for r in range(5):
            rows[r] += ("" if i == 0 else " " * spacing) + glyph[r].replace("#", "██").replace(" ", "  ")
    return rows


# --- panels ---------------------------------------------------------------------------------

def card_panel(info: Info) -> Panel:
    """fastfetch's own layout: title, separator, every `Key: Value` line, the colour palette."""
    rows: Panel = []
    if info.title:
        user, at, host = info.title.partition("@")
        if at:
            rows.append([(0, user, info.accent), (len(user), "@", FG), (len(user) + 1, host, info.accent)])
        else:
            rows.append([(0, info.title, info.accent)])
        rows.append([(0, "-" * len(info.title), FG)])
    for key, value in info.lines:
        rows.append([(0, key, info.accent), (len(key), ": " + value, FG)])
    rows.append([])
    for palette in (BASE, BRIGHT):
        rows.append([(3 * i, "███", c) for i, c in enumerate(palette)])
    return rows


YOU_WIDTH = 46


def you_panel(info: Info) -> Panel:
    """The "you" view with sample facts, for the miniature; the wallpaper counts or invents its own."""
    title = (info.title.partition("@")[0] or "you") + "@desk"
    # as wide as the wallpaper keeps free for it (facts.rs: WIDTH), so the font size is the same
    rows: Panel = [[(0, title, info.accent), (YOU_WIDTH - 1, " ", FG)], [(0, "-" * len(title), FG)]]
    for key, value in (("Keystrokes", "9,412"), ("Clicks", "2,210"), ("Mouse", "1.2 km, mostly in circles"),
                       ("Posture", "shrimp"), ("Coffee", "too much, or not enough"), ("Friends", "me"),
                       ("Free will", "not found"), ("Desktop icons", "afraid of you"),
                       ("Eye contact", "you blinked first"), ("Next move", "you will look at the eye")):
        rows.append([(0, key, info.accent), (len(key), ": " + value, FG)])
    return rows


def hardware_panel(info: Info) -> Panel:
    """The hardware lines, keys aligned; Memory, Swap and Disk get a bar from fastfetch's %."""
    lines = [(k, v) for k, v in info.lines if k.startswith(HARDWARE_KEYS)]
    key_w = max((len(k) for k, _ in lines), default=0) + 2
    rows: Panel = [[(0, "Hardware", info.accent)], [(0, "-" * 8, FG)]]
    for key, value in lines:
        rows.append([(0, key, info.accent), (key_w, value, FG)])
        frac = percent(value)
        if frac is not None:
            rows.append(bar_pieces(key_w, frac, BAR_WIDTH, info.accent))
    return rows


def stats_panel(info: Info, snap: livestats.Snapshot | None, cpu_hist: list[float],
                mem_hist: list[float], now: datetime) -> Panel:
    """A block-digit clock, the date, CPU and memory bars with one-minute sparklines, load, uptime."""
    acc = info.accent
    rows: Panel = [[(0, line, FG)] for line in big_text(now.strftime("%H:%M:%S"))]
    rows += [[], [(0, now.strftime("%A, %d %B %Y"), acc)], []]
    if snap is None:
        rows.append([(0, "reading /proc ...", FG)])
        return rows
    mem = snap.mem_used_kib / snap.mem_total_kib if snap.mem_total_kib else 0.0
    spark_x = 5 + BAR_WIDTH + 9
    for label, frac, hist, col in (("CPU", snap.cpu / 100, cpu_hist, BRIGHT[2]),
                                   ("MEM", mem, mem_hist, BRIGHT[4])):
        rows.append([(0, label, acc), *bar_pieces(5, frac, BAR_WIDTH, acc),
                     (6 + BAR_WIDTH, f"{100 * frac:5.1f}%", FG),
                     (spark_x, livestats.sparkline(hist, SPARK_WIDTH), col, True)])
        if label == "MEM":
            rows.append([(5, f"{livestats.format_gib(snap.mem_used_kib)} / "
                             f"{livestats.format_gib(snap.mem_total_kib)}", FG)])
        else:
            rows.append([])
    rows.append([(0, "LOAD", acc), (5, "  ".join(f"{v:.2f}" for v in snap.load), FG)])
    rows.append([(0, "UP", acc), (5, livestats.format_uptime(snap.uptime_s), FG)])
    return rows


def panel_size(panel: Panel) -> tuple[int, int]:
    width = max((dx + len(t) for row in panel for dx, t, *_ in row), default=0)
    return width, len(panel)


EYE_MIN_BOX = (32, 15)                 # the eye's box when the logo is smaller (cols, rows)


def logo_box(info: Info, eye: bool = False) -> tuple[int, int]:
    """Cells the logo takes; with the eye at least EYE_MIN_BOX, so a small logo (fastfetch's
    fallback Tux is 11x7) still leaves the eye room to be an eye."""
    w = max((sum(len(t) for t, _ in r) for r in info.logo), default=0)
    h = len(info.logo)
    if eye:
        w, h = max(w, EYE_MIN_BOX[0]), max(h, EYE_MIN_BOX[1])
    return w, h


def content_size(info: Info, panels: list[Panel], eye: bool = False) -> tuple[int, int]:
    """Cells the logo box and the widest panel take together, as `Layout.fit` places them."""
    logo_w, logo_h = logo_box(info, eye)
    sizes = [panel_size(p) for p in panels]
    return (logo_w + GAP + max((w for w, _ in sizes), default=0),
            max([logo_h, *(h for _, h in sizes)]))


# --- layout ---------------------------------------------------------------------------------

@dataclass(frozen=True)
class Layout:
    """Where the logo and the panels go: the logo fixed, the frame centred on the screen."""
    col0: int
    row0: int
    panel_col: int

    @classmethod
    def fit(cls, cols: int, rows: int, info: Info, panels: list[Panel],
            eye: bool = False) -> "Layout":
        logo_w, _ = logo_box(info, eye)
        width, height = content_size(info, panels, eye)
        return cls(max(0, (cols - width) // 2), max(0, (rows - height) // 2), logo_w + GAP)

    def grid(self, info: Info, panel: Panel, logo: bool = True) -> Grid:
        """The cells of the logo (unless `logo` is False: the eye takes its place) plus `panel`,
        in screen coordinates; spaces are left out."""
        g: Grid = {}
        for r, row in enumerate(info.logo if logo else []):
            c = self.col0
            for text, color in row:
                for ch in text:
                    if ch != " ":
                        g[(self.row0 + r, c)] = (ch, color)
                    c += 1
        for r, row in enumerate(panel):
            for dx, text, color, *_ in row:
                for i, ch in enumerate(text):
                    if ch != " ":
                        g[(self.row0 + r, self.col0 + self.panel_col + dx + i)] = (ch, color)
        return g

    def instant(self, panel: Panel) -> set:
        """Screen cells of the pieces marked instant (bars, sparklines), blanks included, so a
        shrinking bar or a shifting sparkline clears without scrambling."""
        out = set()
        for r, row in enumerate(panel):
            for dx, text, _, *flag in row:
                if flag and flag[0]:
                    c = self.col0 + self.panel_col + dx
                    out.update((self.row0 + r, c + i) for i in range(len(text)))
        return out
