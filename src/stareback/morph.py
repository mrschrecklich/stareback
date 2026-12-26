"""The morph engine: a grid of character cells that scrambles from what it shows to a new target.

A cell that changes shows its old character, then random glyphs for `window` seconds, then the
new character. Unchanged cells never flicker. Time is always passed in, so this is tested
without a clock.

Cost matters here (this runs all day as a wallpaper): `animating(now)` tells the renderer when
nothing moves, so it can stop drawing until the next target arrives.
"""
from __future__ import annotations

from dataclasses import dataclass

Pos = tuple[int, int]                 # (row, col) in screen cells
Cell = tuple[str, str]                # (character, "#rrggbb")
Grid = dict[Pos, Cell]

GLYPHS = "!<>-_\\/[]{}=+*^?#%&$@~01"
SCRAMBLE = "#7dffa0"


@dataclass(frozen=True)
class Op:
    col: int
    row: int
    text: str
    color: str


@dataclass
class _Change:
    old: Cell | None
    new: Cell | None
    settle: float                      # the new character shows from here on
    window: float                      # it scrambles for this long before `settle`


def _hash(r: int, c: int, k: int, seed: int) -> int:
    h = (seed * 2654435761 ^ r * 73856093 ^ c * 19349663 ^ k * 83492791) & 0xFFFFFFFF
    return h ^ (h >> 15)


class Morph:
    def __init__(self, window: float = 0.35, row_delay: float = 0.12, char_delay: float = 0.012,
                 live_jitter: float = 0.1, glyph_rate: float = 18.0, seed: int = 7,
                 live_window: float = 0.25):
        self.window, self.row_delay, self.char_delay = window, row_delay, char_delay
        self.live_window = live_window
        self.live_jitter, self.glyph_rate, self.seed = live_jitter, glyph_rate, seed
        self.shown: Grid = {}                       # settled cells
        self.changes: dict[Pos, _Change] = {}       # cells on their way to a new character
        self.last_end = 0.0                         # latest settle time handed out
        self.sweep: tuple[float, int, int] | None = None   # the last view sweep: (t, r0, c0)

    # -- targets ------------------------------------------------------------------------------
    def current(self, pos: Pos) -> Cell | None:
        ch = self.changes.get(pos)
        return ch.new if ch else self.shown.get(pos)

    def sweep_slot(self, pos: Pos) -> float | None:
        """When the last view sweep reaches `pos`, or None if it has passed or never started.
        A live change that comes during a sweep waits for this, even at a cell the sweep did not
        change (a sparkline growing into blank space, a digit widening)."""
        if self.sweep is None:
            return None
        t, r0, c0 = self.sweep
        slot = t + self.window + (pos[0] - r0) * self.row_delay + (pos[1] - c0) * self.char_delay
        return slot if slot > t + self.window else None

    def set_target(self, grid: Grid, now: float, mode: str = "view",
                   instant: frozenset[Pos] | set[Pos] = frozenset()) -> int:
        """Morph towards `grid`. `view`: a sweep left to right, top to bottom, over the area that
        changes. `live`: each changed cell after a short random delay. Cells in `instant` change
        without scrambling in `live` mode (bars and sparklines, which move every second).
        Returns how many cells change."""
        self._settle(now)
        if self.sweep is not None and now >= self.last_end:
            self.sweep = None                   # that sweep is over
        changed = [p for p in set(self.shown) | set(self.changes) | set(grid)
                   if self.current(p) != grid.get(p)]
        if not changed:
            return 0
        r0 = min(r for r, _ in changed)
        c0 = min(c for _, c in changed)
        if mode == "view":
            self.sweep = (now, r0, c0)
        for pos in changed:
            r, c = pos
            if mode == "view":
                delay = (r - r0) * self.row_delay + (c - c0) * self.char_delay
            elif mode == "live":
                delay = self.live_jitter * (_hash(r, c, 0, self.seed + 1) % 1000) / 1000
            else:
                raise ValueError(f"unknown morph mode {mode!r}")
            window = self.window if mode == "view" else self.live_window
            settle = now + window + delay
            prior = self.changes.get(pos)       # _settle ran, so a prior one is still under way
            if prior is not None and mode == "live":
                # a live update never overtakes a change under way (a view sweep): the cell
                # keeps its place in time and just lands on the newest target
                prior.new = grid.get(pos)
                continue
            slot = self.sweep_slot(pos) if mode == "live" else None
            if slot is not None and slot > now:
                settle = max(settle, slot)      # wait for the sweep to get here, scrambling in
            elif mode == "live" and pos in instant:
                if grid.get(pos) is None:
                    self.shown.pop(pos, None)
                else:
                    self.shown[pos] = grid[pos]
                continue
            if prior is None:
                old = self.shown.get(pos)
            else:
                old = prior.old                 # it still shows its old character or glyphs
                settle = max(settle, prior.settle)        # a new sweep never makes it earlier
                if now >= prior.settle - prior.window:    # already scrambling: keep scrambling
                    window = settle - now
            self.changes[pos] = _Change(old, grid.get(pos), settle, window)
            self.shown.pop(pos, None)
            self.last_end = max(self.last_end, settle)
        return len(changed)

    def _settle(self, now: float) -> None:
        done = [p for p, ch in self.changes.items() if now >= ch.settle]
        for p in done:
            new = self.changes.pop(p).new
            if new is not None:
                self.shown[p] = new

    # -- state --------------------------------------------------------------------------------
    def animating(self, now: float) -> bool:
        return any(now < ch.settle for ch in self.changes.values())

    def cell_at(self, pos: Pos, now: float) -> Cell | None:
        ch = self.changes.get(pos)
        if ch is None:
            return self.shown.get(pos)
        if now >= ch.settle:
            return ch.new
        if now >= ch.settle - ch.window:
            k = int(now * self.glyph_rate)
            return GLYPHS[_hash(pos[0], pos[1], k, self.seed) % len(GLYPHS)], SCRAMBLE
        return ch.old

    def render(self, now: float) -> list[Op]:
        """Draw ops for `now`: per row, neighbouring cells of one colour become one run, with
        spaces filling the gaps (spaces draw nothing, and fewer runs mean fewer canvas items)."""
        return to_ops(self.grid(now))

    def grid(self, now: float) -> Grid:
        """The cells shown at `now`."""
        self._settle(now)
        return {pos: cell for pos in set(self.shown) | set(self.changes)
                if (cell := self.cell_at(pos, now)) is not None}

    def show(self, grid: Grid) -> None:
        """Take `grid` as what is on the screen now, nothing under way: the next target scrambles
        in from there."""
        self.shown, self.changes, self.sweep = dict(grid), {}, None


def to_ops(grid: Grid) -> list[Op]:
    """Draw ops for a grid: per row, neighbouring cells of one colour become one run, with spaces
    filling the gaps (spaces draw nothing, and fewer runs mean fewer canvas items)."""
    rows: dict[int, list[tuple[int, Cell]]] = {}
    for pos, cell in grid.items():
        if cell[0] != " ":
            rows.setdefault(pos[0], []).append((pos[1], cell))
    ops: list[Op] = []
    for r in sorted(rows):
        run_col, run_color, text = 0, None, ""
        for c, (ch, color) in sorted(rows[r]):
            if color == run_color:
                text += " " * (c - run_col - len(text)) + ch
                continue
            if run_color is not None:
                ops.append(Op(run_col, r, text, run_color))
            run_col, run_color, text = c, color, ch
        if run_color is not None:
            ops.append(Op(run_col, r, text, run_color))
    return ops
