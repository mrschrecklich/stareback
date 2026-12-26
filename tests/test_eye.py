import math

import pytest

from stareback.eye import GLINT, GREYS, LID, Eye, EyeShape, Events, Spring, shades

SHAPE = EyeShape.make(41, 20, 17 / 9)


def eye(**kw) -> Eye:
    return Eye(SHAPE, "#ef2929", events=Events(seed=3), **kw)


def pupil_centre(e: Eye) -> tuple[float, float]:
    """Centre of the empty cells inside the eye opening, i.e. the pupil (row, col)."""
    g = e.grid()
    rows = [r for r, *_ in SHAPE.cells]
    holes = []
    for r in range(SHAPE.height):
        cols = [c for (rr, c) in g if rr == r and g[(rr, c)][1] != LID]
        if len(cols) < 2:
            continue
        lo, hi = min(cols), max(cols)
        holes += [(r, c) for c in range(lo, hi + 1) if (r, c) not in g]
    assert holes, "no pupil found"
    return (sum(r for r, _ in holes) / len(holes), sum(c for _, c in holes) / len(holes))


def test_spring_settles_on_its_target_and_reports_rest():
    s = Spring()
    for i in range(200):
        s.step(0.5, 1 / 20)
    assert s.pos == pytest.approx(0.5, abs=0.004)
    assert s.resting(0.5)
    assert not Spring().resting(0.5)


def test_spring_is_stable_when_a_frame_is_very_late():
    s = Spring()
    s.step(0.5, 0.25)                    # a quarter-second hitch
    assert abs(s.pos) < 1.0 and abs(s.vel) < 50


def test_aim_clamps_and_reports_nearness():
    yaw, pitch, near = Eye.aim(10_000, -10_000)
    assert (yaw, pitch, near) == (0.62, -0.46, 0.0)
    assert Eye.aim(0, 0)[2] == 1.0
    assert Eye.aim(-800, 0)[0] < 0                        # cursor left -> look left


def test_the_pupil_moves_toward_the_cursor():
    straight = eye()
    cr, cc = pupil_centre(straight)
    left, right, down = eye(), eye(), eye()
    left.yaw.pos, right.yaw.pos, down.pitch.pos = -0.5, 0.5, 0.4
    assert pupil_centre(left)[1] < cc - 2
    assert pupil_centre(right)[1] > cc + 2
    assert pupil_centre(down)[0] > cr + 0.5


def test_following_the_cursor_then_coming_to_rest():
    e = eye()
    t = 0.0
    for _ in range(60):                                   # 3 s at 20 fps, cursor far left
        e.step(t, -1500.0, 0.0)
        t += 0.05
    assert e.yaw.pos == pytest.approx(e.target[0], abs=0.01) and e.target[0] < -0.5
    assert not e.yaw.vel > 0.05


def test_pupil_narrows_when_the_cursor_comes_near():
    far, near = eye(), eye()
    for i in range(40):
        far.step(i * 0.05, 1500.0, 0.0)
        near.step(i * 0.05, 30.0, 0.0)
    assert near.pupil < far.pupil - 0.3


def test_blinks_are_seeded_short_and_close_the_lids():
    ev = Events(seed=5)
    samples = [(t / 100, ev.blink_amount(t / 100)) for t in range(0, 2000)]
    starts = [t for (t, b), (_, b0) in zip(samples[1:], samples) if b > 0 and b0 == 0]
    assert starts and starts[0] == pytest.approx(3.2, abs=0.011)
    gaps = [b - a for a, b in zip(starts, starts[1:])]
    assert all(3.4 - 0.02 <= g <= 6.0 + 0.26 for g in gaps)
    assert max(b for _, b in samples) > 0.95
    same = Events(seed=5)
    assert [same.blink_amount(t / 100) for t in range(0, 2000)] == [b for _, b in samples]
    open_eye, shut = eye(), eye()
    shut.blink = 1.0
    assert len(shut.grid()) < len(open_eye.grid()) / 3


def test_glances_only_after_the_cursor_rests():
    ev = Events(seed=9)
    assert ev.glance_offset(10.0, rested_for=1.0) == (0.0, 0.0)
    offsets = {ev.glance_offset(10.0 + i * 0.5, rested_for=4.0 + i * 0.5) for i in range(40)}
    assert len(offsets) >= 3
    assert all(abs(y) <= 0.28 and abs(p) <= 0.16 for y, p in offsets)


def test_a_resting_eye_is_idle_and_identical_states_give_identical_grids():
    e = eye()
    e.events.next_blink = math.inf                        # no blink due in this test
    t = 0.0
    for i in range(40):                                   # the cursor drifts for 2 s ...
        e.step(t, 300.0 + i, 120.0)
        t += 0.05
    for _ in range(20):                                   # ... then rests for 1 s
        e.step(t, 340.0, 120.0)
        t += 0.05
    assert not e.busy()
    g1 = e.grid(10, 5)
    e.step(t, 340.0, 120.0)
    assert e.grid(10, 5) == g1
    # asleep until the first idle glance, 4 s after the cursor stopped
    assert e.next_wake(t, 20) == pytest.approx(e.rested_since + 4.0)
    assert e.next_wake(t, 20) > t + 2.0


def test_a_moving_eye_wakes_at_the_eye_frame_rate():
    e = eye()
    e.step(0.0, 0.0, 0.0)
    e.step(0.05, -1500.0, 0.0)
    assert e.busy() and e.next_wake(0.05, 20) == pytest.approx(0.1)


def test_grid_stays_in_the_box_and_uses_few_colours():
    e = eye()
    e.yaw.pos, e.pitch.pos = 0.6, -0.45
    g = e.grid(100, 30)
    assert all(30 <= r < 50 and 100 <= c < 141 for r, c in g)
    palette = set(shades("#ef2929", "#0b0e14")) | set(GREYS) | {GLINT, LID}
    assert {col for _, col in g.values()} <= palette      # few fixed colours: runs merge


def test_the_first_glance_comes_at_four_seconds_of_rest():
    ev = Events(seed=9)
    t, glance_at = 0.0, None
    while t < 8.0:
        if ev.glance_offset(t, rested_for=t) != (0.0, 0.0):
            glance_at = t
            break
        t += 0.05
    assert glance_at == pytest.approx(4.0, abs=0.051)


def test_blink_times_do_not_depend_on_how_often_glances_were_asked_for():
    quiet, busy = Events(seed=4), Events(seed=4)
    for i in range(400):
        busy.glance_offset(i * 0.05, rested_for=i * 0.05)   # rests from t=0: glances from 4 s
    assert busy.glance != (0.0, 0.0)
    a = [quiet.blink_amount(t / 20) for t in range(400)]
    b = [busy.blink_amount(t / 20) for t in range(400)]
    assert a == b
