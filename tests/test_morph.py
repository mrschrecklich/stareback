import pytest

from stareback.morph import SCRAMBLE, Morph, Op

W = "#ffffff"
R = "#ff0000"


def grid(rows: dict[int, str], color: str = W, col0: int = 0) -> dict:
    return {(r, col0 + c): (ch, color) for r, text in rows.items() for c, ch in enumerate(text)
            if ch != " "}


def settled(m: Morph, t: float = 1000.0) -> dict:
    return {(op.row, op.col): op.text for op in m.render(t)}


def test_first_target_scrambles_in_then_shows_exactly():
    m = Morph(window=0.3, row_delay=0.1, char_delay=0.01)
    assert m.set_target(grid({0: "ab", 1: "cd"}), now=0.0) == 4
    assert m.render(0.0) and {op.color for op in m.render(0.0)} == {SCRAMBLE}   # (0,0) scrambles at once
    assert m.animating(0.2)
    assert m.render(5.0) == [Op(0, 0, "ab", W), Op(0, 1, "cd", W)]
    assert not m.animating(5.0)


def test_each_cell_goes_old_then_scramble_then_new():
    m = Morph(window=0.3, row_delay=0.1, char_delay=0.01)
    m.set_target(grid({0: "aaaa"}), now=0.0)
    m.render(10.0)
    m.set_target(grid({0: "abab"}), now=10.0)
    # changed cells are columns 1 and 3; the sweep starts at column 1 (the first changed one)
    s1 = 10.0 + 0.3
    s3 = 10.0 + 0.3 + 2 * 0.01
    assert m.cell_at((0, 3), s3 - 0.3 - 0.001) == ("a", W)                 # old, before its window
    assert m.cell_at((0, 3), s3 - 0.1)[1] == SCRAMBLE                      # scrambling
    assert m.cell_at((0, 3), s3) == ("b", W)                               # new, from settle on
    assert m.cell_at((0, 1), s1) == ("b", W)


def test_unchanged_cells_never_scramble():
    m = Morph()
    m.set_target(grid({0: "12:34:56"}), now=0.0)
    m.render(10.0)
    assert m.set_target(grid({0: "12:34:57"}), now=10.0, mode="live") == 1
    for t in (10.0, 10.1, 10.2, 10.3, 10.4, 10.5, 11.0):
        for c in range(7):
            assert m.cell_at((0, c), t) == ("12:34:5"[c], W)


def test_same_target_changes_nothing():
    m = Morph()
    g = grid({0: "abc"})
    m.set_target(g, 0.0)
    m.render(5.0)
    assert m.set_target(dict(g), 5.0) == 0
    assert not m.animating(5.0)


def test_live_mode_settles_within_window_plus_jitter():
    m = Morph(window=0.3, live_jitter=0.15)
    m.set_target(grid({0: "0000000000"}), 0.0)
    m.render(10.0)
    m.set_target(grid({0: "1111111111"}), 10.0, mode="live")
    assert m.animating(10.3)
    assert not m.animating(10.0 + 0.3 + 0.15)
    assert m.render(10.5) == [Op(0, 0, "1111111111", W)]


def test_view_mode_sweeps_rows_then_columns():
    m = Morph(window=0.3, row_delay=0.1, char_delay=0.01)
    m.set_target(grid({0: "abc", 2: "def"}), 0.0)
    s = m.changes
    assert s[(0, 0)].settle == pytest.approx(0.3)
    assert s[(0, 2)].settle == pytest.approx(0.32)
    assert s[(2, 0)].settle == pytest.approx(0.5)


def test_removed_cells_scramble_out_and_disappear():
    m = Morph(window=0.3)
    m.set_target(grid({0: "abc"}), 0.0)
    m.render(10.0)
    m.set_target({}, 10.0)
    assert m.render(10.0)                       # (0,0) is scrambling out
    assert m.render(20.0) == []
    assert m.shown == {} and m.changes == {}


def test_retarget_while_scrambling_keeps_scrambling_and_lands_on_the_latest():
    m = Morph(window=0.3, live_jitter=0.0)
    m.set_target(grid({0: "a"}), 0.0)
    m.render(10.0)
    m.set_target(grid({0: "b"}), 10.0, mode="live")       # scrambles 10.0 .. 10.3
    m.set_target(grid({0: "c"}), 10.1, mode="live")       # mid-scramble: no flash of the old "a"
    assert m.cell_at((0, 0), 10.15)[1] == SCRAMBLE
    assert m.cell_at((0, 0), 10.4) == ("c", W)


def test_render_merges_same_colour_neighbours_and_fills_gaps():
    m = Morph()
    g = {**grid({0: "ab  cd"}), **grid({0: "X"}, R, col0=7), **grid({0: "e"}, col0=9)}
    m.set_target(g, 0.0)
    assert m.render(10.0) == [Op(0, 0, "ab  cd", W), Op(7, 0, "X", R), Op(9, 0, "e", W)]


def test_unknown_mode_is_refused():
    with pytest.raises(ValueError):
        Morph().set_target(grid({0: "a"}), 0.0, mode="sideways")


def test_instant_cells_change_without_scrambling_in_live_mode():
    m = Morph(window=0.3)
    m.set_target(grid({0: "##  12"}), 0.0)
    m.render(10.0)
    bar = {(0, 0), (0, 1), (0, 2), (0, 3)}
    assert m.set_target(grid({0: "### 13"}), 10.0, "live", instant=bar) == 2
    assert m.cell_at((0, 2), 10.0) == ("#", W)                     # the bar grew at once
    assert m.cell_at((0, 5), 10.0) == ("2", W)                     # the digit still waits ...
    assert m.render(11.0) == [Op(0, 0, "### 13", W)]               # ... and settles later


def test_instant_cell_that_empties_is_cleared():
    m = Morph()
    m.set_target(grid({0: "###"}), 0.0)
    m.render(10.0)
    m.set_target(grid({0: "#"}), 10.0, "live", instant={(0, 0), (0, 1), (0, 2)})
    assert m.render(10.0) == [Op(0, 0, "#", W)]
    assert not m.animating(10.0)


def test_instant_is_ignored_when_the_view_changes():
    m = Morph(window=0.3)
    m.set_target(grid({0: "a"}), 0.0)
    m.render(10.0)
    m.set_target(grid({0: "b"}), 10.0, "view", instant={(0, 0)})
    assert m.cell_at((0, 0), 10.1)[1] == SCRAMBLE


def test_live_changes_use_the_shorter_live_window():
    m = Morph(window=0.35, live_window=0.25, live_jitter=0.0)
    m.set_target(grid({0: "a"}), 0.0)
    m.render(10.0)
    m.set_target(grid({0: "b"}), 10.0, "live")
    assert m.cell_at((0, 0), 10.249)[1] == SCRAMBLE
    assert m.cell_at((0, 0), 10.25) == ("b", W)


def test_a_live_tick_during_a_view_sweep_never_overtakes_the_sweep():
    # the next second's update made bars and sparklines settle ahead of the sweep
    m = Morph(window=0.35, row_delay=0.12, char_delay=0.012)
    old = grid({r: "o" * 40 for r in range(20)})
    m.set_target(old, 0.0)
    m.render(100.0)
    new = grid({r: "n" * 40 for r in range(20)})
    m.set_target(new, 100.0, "view")
    low = (19, 39)                                  # the sweep reaches it last
    sweep_settle = m.changes[low].settle
    assert sweep_settle > 102.0
    newer = dict(new)
    newer[low] = ("N", W)                           # a live change to that cell at +1 s
    m.set_target(newer, 101.0, "live", instant={low})
    assert m.cell_at(low, 101.0) == ("o", W)        # still the old character
    assert m.changes[low].settle == sweep_settle    # keeps its place in the sweep
    assert m.cell_at(low, sweep_settle) == ("N", W) # and lands on the newest target


def test_a_live_change_at_a_cell_the_sweep_left_alone_still_waits_for_the_sweep():
    # a sparkline growing into blank space, or a digit widening, during a sweep
    m = Morph(window=0.35, row_delay=0.12, char_delay=0.012)
    m.set_target(grid({r: "o" * 40 for r in range(20)}), 0.0)
    m.render(100.0)
    new = grid({r: "n" * 40 for r in range(20)})
    m.set_target(new, 100.0, "view")
    last = m.changes[(19, 39)].settle
    blank_instant, blank_plain = (19, 45), (19, 46)        # blank before and after the sweep
    newer = dict(new)
    newer[blank_instant] = ("▇", W)
    newer[blank_plain] = ("7", W)
    m.set_target(newer, 101.0, "live", instant={blank_instant})
    for pos in (blank_instant, blank_plain):
        settle = m.changes[pos].settle
        assert settle >= last                              # no earlier than its sweep neighbours
        assert m.cell_at(pos, settle - 0.01)[1] == SCRAMBLE
        assert m.cell_at(pos, settle)[0] == newer[pos][0]


def test_once_the_sweep_is_over_live_changes_are_quick_again():
    m = Morph(window=0.35, row_delay=0.12, char_delay=0.012)
    m.set_target(grid({0: "abc"}), 0.0, "view")
    m.render(100.0)
    m.set_target(grid({0: "abd"}), 100.0, "live", instant={(0, 2)})
    assert m.cell_at((0, 2), 100.0) == ("d", W)            # instant, as before
    m.set_target(grid({0: "abe"}), 100.5, "live")
    assert m.changes[(0, 2)].settle <= 100.5 + 0.25 + 0.1


def test_a_second_sweep_never_settles_a_cell_earlier_and_keeps_it_scrambling():
    # a view switch while the previous sweep still runs (short --period)
    m = Morph(window=0.35, row_delay=0.12, char_delay=0.012)
    m.set_target(grid({r: "a" * 30 for r in range(20)}), 0.0)
    m.render(100.0)
    m.set_target(grid({r: "b" * 30 for r in range(20)}), 100.0, "view")
    late, early = (19, 29), (5, 0)      # (5,0) scrambles 100.60-100.95
    late_a, early_a = m.changes[late].settle, m.changes[early].settle
    assert m.cell_at(early, 100.6)[1] == SCRAMBLE          # scrambling at the switch
    m.set_target(grid({r: "c" * 30 for r in range(20)}), 100.6, "view")
    assert m.changes[late].settle >= late_a
    end = m.changes[early].settle
    assert end >= early_a
    t = 100.6
    while t < end - 1e-9:
        assert m.cell_at(early, t)[1] == SCRAMBLE          # no glimpse of "a" between sweeps
        t += 0.05
    assert m.cell_at(early, end) == ("c", W)


def test_a_second_sweep_starting_lower_down_still_never_makes_a_cell_earlier():
    # the new sweep starts at row 15, so its own timing alone would land (19, 29) 0.8 s early
    m = Morph(window=0.35, row_delay=0.12, char_delay=0.012)
    m.set_target(grid({r: "a" * 30 for r in range(20)}), 0.0)
    m.render(100.0)
    m.set_target(grid({r: "b" * 30 for r in range(20)}), 100.0, "view")
    late_a = m.changes[(19, 29)].settle
    third = grid({r: ("b" if r < 15 else "c") * 30 for r in range(20)})
    m.set_target(third, 101.0, "view")
    assert 101.0 + 0.35 + 4 * 0.12 + 29 * 0.012 < late_a      # the case this test is about
    assert m.changes[(19, 29)].settle == late_a
