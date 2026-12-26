"""The eye's shading, made cheaper, must give
exactly the grid it gave before. `reference_grid` is `Eye.grid` as it was before,
kept here unchanged as the oracle."""
import math
import random

import pytest

from stareback.eye import (GLINT, GREYS, LID, LIMBAL, OUTER, PUPIL_R, RAMP, Eye, EyeShape,
                              Events)
from stareback.morph import Grid


def _clamp(x, lo, hi):
    return lo if x < lo else hi if x > hi else x


def _smoothstep(e0, e1, x):
    t = _clamp((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def reference_grid(self: Eye, col0: int = 0, row0: int = 0) -> Grid:
    yaw, pitch = self.yaw.pos, self.pitch.pos
    cy, sy = math.cos(-yaw), math.sin(-yaw)
    cp, sp = math.cos(pitch), math.sin(pitch)
    lid = self.lid_base * (1.0 - self.blink)
    pupil_r = PUPIL_R * self.pupil
    shift = pitch * 0.32
    row_h = self.shape.aspect * 2.92 / self.shape.width
    out: Grid = {}
    for r, c, ax, ay, nx, ny, nz in self.shape.cells:
        tx, ty = ax, ay
        q = _clamp(1.0 - (tx / 1.46) ** 2, 0.0, 1.0)
        arch = q ** 0.75
        uy = -lid * 1.0 * arch + shift * 0.62
        ly = lid * 0.9 * arch + shift * 0.34
        if abs(tx) >= 1.46:
            continue
        if not (uy < ty < ly):
            if (0 <= uy - ty < row_h * 0.55 or 0 <= ty - ly < row_h * 0.45) and q > 0.02:
                out[(row0 + r, col0 + c)] = ("=" if lid > 0.08 else "-", LID)
            continue
        x1 = nx * cy + nz * sy
        z1 = -nx * sy + nz * cy
        y2 = ny * cp - z1 * sp
        z2 = ny * sp + z1 * cp
        proj = 0.54 / max(z2 + 0.50, 0.35)
        u, v = x1 * proj, y2 * proj
        rad = math.hypot(u, v)
        shadow = _smoothstep(0.0, 0.14, ty - uy) * _smoothstep(0.0, 0.06, ly - ty)
        g1 = (ax + 0.16 - yaw * 0.9) ** 2 + (ay + 0.14 - pitch * 0.9) ** 2
        if g1 < 0.006 and rad < OUTER:
            out[(row0 + r, col0 + c)] = ("@", GLINT)
            continue
        if rad < pupil_r:
            continue
        if rad < OUTER:
            ang = math.atan2(v, u)
            fib = 0.42 + 0.58 * abs(math.sin(ang * 28.0 + math.sin(rad * 25.0) * 1.6))
            lum = fib * (0.3 if rad > OUTER - LIMBAL else 1.0) * (0.35 + 0.65 * shadow)
            palette = self.iris
        else:
            lum = _clamp(0.95 - (rad - OUTER) * 1.6 - 0.25 * (1.0 - nz), 0.22, 1.0)
            lum *= 0.35 + 0.65 * shadow
            palette = GREYS
        k = min(len(RAMP) - 1, int(lum * len(RAMP)))
        if k == 0:
            continue
        out[(row0 + r, col0 + c)] = (RAMP[k], palette[min(len(palette) - 1, int(lum * len(palette)))])
    return out


def poses():
    """The corners and middle of the gaze range at every blink and pupil step, then seeded
    random poses, which land between the steps where a glyph threshold may sit."""
    fixed = [(y, p, pu, b) for y in (-0.62, 0.0, 0.62) for p in (-0.46, 0.0, 0.46)
             for pu in (0.66, 1.0, 1.12) for b in (0.0, 0.5, 0.95, 1.0)]
    rng = random.Random(20261212)
    loose = [(rng.uniform(-0.62, 0.62), rng.uniform(-0.46, 0.46), rng.uniform(0.66, 1.12),
              rng.choice((0.0, 0.0, rng.random()))) for _ in range(300)]
    return fixed + loose


# 43x20 is the box on a 3440x1440 screen, 32x15 the default, 12x6 the smallest; past about 100 columns the
# outermost cells sit at the almond's tips, where no lid edge may be drawn (q <= 0.02)
@pytest.mark.parametrize("w, h, aspect", [(43, 20, 1.9), (32, 15, 17 / 9), (12, 6, 2.1),
                                          (41, 20, 17 / 9), (120, 6, 1.9)])
def test_the_shading_gives_the_reference_grid(w, h, aspect):
    e = Eye(EyeShape.make(w, h, aspect), "#e95420", events=Events(seed=3))
    for yaw, pitch, pupil, blink in poses():
        e.yaw.pos, e.pitch.pos, e.pupil, e.blink = yaw, pitch, pupil, blink
        assert e.grid(7, 3) == reference_grid(e, 7, 3), (yaw, pitch, pupil, blink)


def test_the_shading_gives_the_reference_grid_along_a_followed_cursor():
    e = Eye(EyeShape.make(43, 20, 1.9), "#3584e4", events=Events(seed=5))
    for i in range(200):
        t = i / 20
        e.step(t, 1100 * math.cos(t * 0.9), 500 * math.sin(t * 1.3))
        assert e.grid(10, 5) == reference_grid(e, 10, 5), t
