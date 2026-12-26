"""An ASCII eye that looks at the cursor, in place of the distro logo.

Parts of this file are a Python translation of asciieye by excepterr
(https://github.com/excepterr/asciieye, MIT, notice below): from `Shade::pixel` (src/engine.rs)
the eyeball rotation and projection, lid arch, lid shadow, iris fibres, limbal ring, sclera
shading and glint; from `step_physics` (src/engine.rs) the gaze spring, clamps, pupil response
and the lid opening scaled by the blink; from src/main.rs the blink timing and the 10-level glyph
ramp ` .:-=+*#%@` (its DOTS preset). They are cut down and retuned for a 43x20 cell grid. The
cell layout, colours, glance logic and everything about cost are this project's own; the idle
rule (a blink keeps the eye busy) matches asciieye's.

Everything here is pure: time, the cursor and random draws are passed in or seeded, so it is
tested without a screen or a clock. Cost matters (it runs all day): `Eye.busy()` says when the
eye moves, so the renderer can stop drawing it while nothing does.

asciieye's licence, which covers the translated parts:

    MIT License

    Copyright (c) 2026 excepterr

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
    SOFTWARE.
"""
from __future__ import annotations

import math
import random
from dataclasses import dataclass, field

from .morph import Grid

RAMP = " .:-=+*#%@"
OUTER = 0.17                       # iris radius in projected units (about 1/3 of the width)
PUPIL_R = 0.068                    # pupil radius at scale 1
LIMBAL = 0.018                     # the dark ring at the iris edge
GREYS = ("#4a4f5a", "#7c818c", "#aeb3bd", "#dfe3ea")
LID = "#5a1414"
GLINT = "#ffffff"
assert PUPIL_R * 1.12 < OUTER          # Eye.grid tests the pupil inside the iris branch


def _clamp(x: float, lo: float, hi: float) -> float:
    return lo if x < lo else hi if x > hi else x


def _smoothstep(e0: float, e1: float, x: float) -> float:
    t = _clamp((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def _odd_pupil(shape: str, u: float, v: float, r: float) -> bool:
    if shape == "slit":
        return abs(u) < 0.3 * r * (1.0 - (v / (2.2 * r)) ** 2)
    return math.hypot(abs(u) - 0.95 * r, v) < 0.6 * r            # double


def shades(accent: str, bg: str, n: int = 4) -> tuple[str, ...]:
    """`n` steps from dim to full `accent`, blended toward `bg`."""
    a = [int(accent[i:i + 2], 16) for i in (1, 3, 5)]
    b = [int(bg[i:i + 2], 16) for i in (1, 3, 5)]
    out = []
    for k in range(1, n + 1):
        f = 0.35 + 0.65 * k / n
        out.append("#" + "".join(f"{round(y + (x - y) * f):02x}" for x, y in zip(a, b)))
    return tuple(out)


# --- shape: computed once per eye box --------------------------------------------------------

@dataclass(frozen=True)
class EyeShape:
    """Per-cell coordinates of an eye box of `width` x `height` cells. `aspect` is a cell's
    height over its width (about 1.9 for DejaVu Sans Mono). `shading` holds, for the cells
    inside the almond, what `Eye.grid` would otherwise work out again every frame. Build one
    with `make`: built directly, `shading` is empty and the eye draws nothing."""
    width: int
    height: int
    aspect: float
    cells: tuple = field(repr=False, default=())   # (r, c, ax, ay, nx, ny, nz)
    shading: tuple = field(repr=False, default=())
    # (r, c, ay, nx, ny, nz, arch, lid edge allowed, ax + 0.16, ay + 0.14, 0.25 * (1 - nz))

    @classmethod
    def make(cls, width: int, height: int, aspect: float) -> "EyeShape":
        unit = 2.92 / width                         # almond half-width 1.46 across the box
        cells, shading = [], []
        for r in range(height):
            ay = (r - (height - 1) / 2) * unit * aspect
            for c in range(width):
                ax = (c - (width - 1) / 2) * unit
                d = math.hypot(ax, ay)
                if d < 1.0:
                    nx, ny, nz = ax, ay, math.sqrt(1.0 - d * d)
                else:                               # the almond's corners: the ball's rim
                    nx, ny, nz = ax / d, ay / d, 0.0
                cells.append((r, c, ax, ay, nx, ny, nz))
                if abs(ax) >= 1.46:
                    continue                        # outside the almond: never drawn
                q = _clamp(1.0 - (ax / 1.46) ** 2, 0.0, 1.0)
                shading.append((r, c, ay, nx, ny, nz, q ** 0.75, q > 0.02, ax + 0.16,
                                ay + 0.14, 0.25 * (1.0 - nz)))
        return cls(width, height, aspect, tuple(cells), tuple(shading))


# --- motion ----------------------------------------------------------------------------------

@dataclass
class Spring:
    """A spring-damped value moving toward a target (asciieye's defaults: 78 / 14.5)."""
    pos: float = 0.0
    vel: float = 0.0
    stiffness: float = 78.0
    damping: float = 14.5

    def step(self, target: float, dt: float) -> None:
        # several small steps keep it stable when a frame comes late
        n = max(1, math.ceil(dt / 0.01))
        h = dt / n
        for _ in range(n):
            self.vel += ((target - self.pos) * self.stiffness - self.vel * self.damping) * h
            self.pos += self.vel * h

    def resting(self, target: float, eps: float = 0.004) -> bool:
        return abs(target - self.pos) < eps and abs(self.vel) < eps * 10


@dataclass
class Events:
    """Seeded random times: blinks every 3.4-6 s; glances every 2-6 s once the cursor rests."""
    seed: int = 11
    blink_len: float = 0.24
    rest_before_glance: float = 4.0

    def __post_init__(self):
        self._rng = random.Random(self.seed)               # blinks
        self._glance_rng = random.Random(self.seed + 1)    # glances: own stream, so blink times
                                                           # do not depend on how often it ran
        self.next_blink = 3.2
        self.blink_start = -10.0
        self.next_glance = math.inf
        self.glance = (0.0, 0.0)

    def blinking(self, t: float) -> bool:
        return 0.0 <= t - self.blink_start < self.blink_len

    def blink_amount(self, t: float) -> float:
        """0 open .. 1 shut, a sine over `blink_len`, as asciieye does."""
        if t >= self.next_blink and t - self.blink_start > self.blink_len:
            self.blink_start = t
            self.next_blink = t + self._rng.uniform(3.4, 6.0)
        phase = (t - self.blink_start) / self.blink_len
        return math.sin(math.pi * phase) if 0.0 <= phase < 1.0 else 0.0

    def glance_offset(self, t: float, rested_for: float) -> tuple[float, float]:
        """A small (yaw, pitch) offset that changes now and then while the cursor rests."""
        if rested_for < self.rest_before_glance:
            self.glance = (0.0, 0.0)
            self.next_glance = t + (self.rest_before_glance - rested_for)
            return self.glance
        if t >= self.next_glance:
            self.glance = (self._glance_rng.uniform(-0.28, 0.28),
                           self._glance_rng.uniform(-0.16, 0.16))
            self.next_glance = t + self._glance_rng.uniform(2.0, 6.0)
        return self.glance

    def next_event(self, t: float, rested_for: float) -> float:
        nxt = self.next_blink if t < self.next_blink else t + self.blink_len
        if rested_for >= self.rest_before_glance:
            nxt = min(nxt, self.next_glance)
        else:
            nxt = min(nxt, t + (self.rest_before_glance - rested_for))
        return nxt


@dataclass
class Eye:
    """Gaze, pupil and lids, stepped by the renderer with the cursor's offset from the eye."""
    shape: EyeShape
    accent: str
    bg: str = "#0b0e14"
    yaw: Spring = field(default_factory=Spring)
    pitch: Spring = field(default_factory=Spring)
    pupil: float = 1.0
    lid_base: float = 0.85
    events: Events = field(default_factory=Events)
    last_t: float | None = None
    last_cursor: tuple[float, float] | None = None
    rested_since: float = 0.0
    target: tuple[float, float] = (0.0, 0.0)
    pupil_target: float = 1.0
    blink: float = 0.0
    blinking: bool = False
    pupil_shape: str = ""              # "": round; slit or double (the weird part's scenes)

    def __post_init__(self):
        self.iris = shades(self.accent, self.bg)

    @staticmethod
    def aim(dx: float, dy: float, reach: float = 1600.0) -> tuple[float, float, float]:
        """(yaw, pitch, nearness 0..1) for a cursor `dx`, `dy` pixels from the eye's centre."""
        mx, my = dx / reach, dy / reach
        yaw = _clamp(mx * 0.9, -0.62, 0.62)
        pitch = _clamp(my * 0.9, -0.46, 0.46)
        near = _clamp(1.0 - math.hypot(dx, dy) / 900.0, 0.0, 1.0)
        return yaw, pitch, near

    def step(self, t: float, dx: float, dy: float) -> None:
        dt = 0.0 if self.last_t is None else _clamp(t - self.last_t, 0.0, 0.25)
        self.last_t = t
        cursor = (round(dx), round(dy))
        if cursor != self.last_cursor:
            self.rested_since = t
            self.last_cursor = cursor
        yaw, pitch, near = self.aim(dx, dy)
        gy, gp = self.events.glance_offset(t, t - self.rested_since)
        self.target = (_clamp(yaw + gy, -0.62, 0.62), _clamp(pitch + gp, -0.46, 0.46))
        self.yaw.step(self.target[0], dt)
        self.pitch.step(self.target[1], dt)
        self.pupil_target = 1.12 - 0.46 * near
        self.pupil += (self.pupil_target - self.pupil) * min(1.0, dt * 11.0)
        self.blink = self.events.blink_amount(t)
        self.blinking = self.events.blinking(t)    # 0 at its first instant, but under way

    def busy(self) -> bool:
        """True while anything is still moving: gaze, pupil or a blink."""
        return not (self.yaw.resting(self.target[0]) and self.pitch.resting(self.target[1])
                    and abs(self.pupil - self.pupil_target) < 0.01 and not self.blinking)

    def next_wake(self, t: float, fps: float) -> float:
        if self.busy():
            return t + 1.0 / fps
        return self.events.next_event(t, t - self.rested_since)

    # -- shading --------------------------------------------------------------------------------
    def grid(self, col0: int = 0, row0: int = 0) -> Grid:
        """The eye's cells in screen coordinates; empty cells are left out.

        It runs at the eye frame rate (20 a second by default) while the eye moves, so what
        stays the same across a frame is worked out once above the loop, what stays the same
        across frames once in `EyeShape.make`, and `_clamp` and `_smoothstep` are written out
        inline. Each sum keeps its order, so the result is the same to the bit as the plain
        form, which
        tests/test_eye_shading.py keeps as its reference."""
        yaw, pitch = self.yaw.pos, self.pitch.pos
        cy, sy = math.cos(-yaw), math.sin(-yaw)
        cp, sp = math.cos(pitch), math.sin(pitch)
        lid = self.lid_base * (1.0 - self.blink)
        lid_lo = lid * 0.9
        pupil_r = PUPIL_R * self.pupil
        shift = pitch * 0.32
        shift_up, shift_lo = shift * 0.62, shift * 0.34
        row_h = self.shape.aspect * 2.92 / self.shape.width
        edge_up, edge_lo = row_h * 0.55, row_h * 0.45
        lid_cell = ("=" if lid > 0.08 else "-", LID)
        glint_x, glint_y = yaw * 0.9, pitch * 0.9
        inner = OUTER - LIMBAL
        round_pupil = not self.pupil_shape
        iris, n_iris, n_grey, top = self.iris, len(self.iris), len(GREYS), len(RAMP) - 1
        hypot, atan2, sin = math.hypot, math.atan2, math.sin
        out: Grid = {}
        for r, c, ty, nx, ny, nz, arch, edge_ok, gx, gy, rim in self.shape.shading:
            uy = -lid * arch + shift_up
            ly = lid_lo * arch + shift_lo
            if not (uy < ty < ly):
                # lid edges: the cell just outside the opening, about half a row thick
                if edge_ok and (0 <= uy - ty < edge_up or 0 <= ty - ly < edge_lo):
                    out[(row0 + r, col0 + c)] = lid_cell
                continue
            # turn the ball: yaw about the vertical axis, pitch about the horizontal one
            x1 = nx * cy + nz * sy
            z1 = -nx * sy + nz * cy
            z2 = ny * sp + z1 * cp + 0.50
            proj = 0.54 / (z2 if z2 > 0.35 else 0.35)
            u, v = x1 * proj, (ny * cp - z1 * sp) * proj
            rad = hypot(u, v)
            if rad < OUTER:   # the pupil lies inside the iris: PUPIL_R * 1.12 < OUTER
                if (gx - glint_x) ** 2 + (gy - glint_y) ** 2 < 0.006:       # the glint
                    out[(row0 + r, col0 + c)] = ("@", GLINT)
                    continue
                if (rad < pupil_r if round_pupil else
                        _odd_pupil(self.pupil_shape, u, v, pupil_r)):
                    continue                     # the pupil: background shows through
            a = (ty - uy) / 0.14                 # the lid's shadow: two smoothsteps
            a = 0.0 if a < 0.0 else 1.0 if a > 1.0 else a
            b = (ly - ty) / 0.06
            b = 0.0 if b < 0.0 else 1.0 if b > 1.0 else b
            shade = 0.35 + 0.65 * (a * a * (3 - 2 * a) * (b * b * (3 - 2 * b)))
            if rad < OUTER:
                fib = 0.42 + 0.58 * abs(sin(atan2(v, u) * 28.0 + sin(rad * 25.0) * 1.6))
                lum = fib * (0.3 if rad > inner else 1.0) * shade
                k = int(lum * n_iris)
                color = iris[k if k < n_iris else n_iris - 1]
            else:
                lum = 0.95 - (rad - OUTER) * 1.6 - rim
                lum = (0.22 if lum < 0.22 else 1.0 if lum > 1.0 else lum) * shade
                k = int(lum * n_grey)
                color = GREYS[k if k < n_grey else n_grey - 1]
            k = int(lum * (top + 1))
            if k == 0:
                continue
            out[(row0 + r, col0 + c)] = (RAMP[k if k < top else top], color)
        return out
