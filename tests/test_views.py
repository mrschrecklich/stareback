from datetime import datetime
from pathlib import Path

import pytest

from stareback import sysinfo, views
from stareback.livestats import Snapshot

FIX = Path(__file__).parent / "fixtures"
NOW = datetime(2026, 12, 9, 15, 30, 45)
TITLE, LINES = sysinfo.parse_info((FIX / "ff-info-pipe.txt").read_text())
LOGO = sysinfo.parse_ansi((FIX / "ff-logo-ubuntu.ansi").read_text())
INFO = sysinfo.Info(TITLE, LINES, LOGO, sysinfo.dominant_colour(LOGO))
SNAP = Snapshot(cpu=40.0, mem_used_kib=4 * 1048576, mem_total_kib=16 * 1048576,
                uptime_s=3660, load=(0.5, 0.4, 0.3))


def texts(panel):
    return ["".join(piece[1] for piece in row) for row in panel]


def joined(panel):
    """Each row as it reads on screen (pieces placed at their offsets)."""
    out = []
    for row in panel:
        line = ""
        for dx, t, *_ in sorted(row, key=lambda piece: piece[0]):
            line += " " * (dx - len(line)) + t
        out.append(line)
    return out


@pytest.mark.parametrize("value,expected", [
    ("3.66 GiB / 15.53 GiB (23%)", 0.23), ("152.38 GiB / 476.94 GiB (32%) - ext4", 0.32),
    ("0 B / 2.00 GiB (0%)", 0.0), ("AMD Ryzen 7 1234 (12) @ 4.30 GHz", None),
])
def test_percent_reads_fastfetchs_bracketed_share(value, expected):
    assert views.percent(value) == expected


def test_card_panel_is_fastfetchs_layout():
    rows = joined(views.card_panel(INFO))
    assert rows[0] == "nora@nora-PC"
    assert rows[1] == "------------"
    assert rows[2] == "OS: Ubuntu 22.04.5 LTS (Jammy Jellyfish) x86_64"
    assert rows[-3] == ""
    assert rows[-1] == "███" * 8


def test_hardware_panel_lists_hardware_with_bars():
    rows = joined(views.hardware_panel(INFO))
    assert rows[:2] == ["Hardware", "--------"]
    keys = [r.split("  ")[0] for r in rows[2:] if r and not r.startswith(" ")]
    assert "Host" in keys and "CPU" in keys and "Memory" in keys and "Disk (/)" in keys
    assert not any(k.startswith(("OS", "Kernel", "Shell", "Locale")) for k in keys)
    i = next(i for i, r in enumerate(rows) if r.startswith("Memory"))
    assert rows[i + 1].strip() == "█" * 7 + "░" * 23      # 23 % of 30 cells
    # values line up in one column
    starts = {len(r) - len(r[len(r.split("  ")[0]):].lstrip()) for r in rows[2:] if r and not r.startswith(" ")}
    assert len(starts) == 1


def test_hardware_order_follows_fastfetch():
    keys = [k for k, _ in INFO.lines if k.startswith(views.HARDWARE_KEYS)]
    rows = views.hardware_panel(INFO)
    shown = [row[0][1] for row in rows[2:] if row and row[0][0] == 0]
    assert shown == keys


def test_big_text_digits_are_five_rows_of_blocks():
    rows = views.big_text("10:2")
    assert len(rows) == 5 and len({len(r) for r in rows}) == 1
    # "1" (6 cells), 2 spaces, "0", 2 spaces, ":" (2 cells, blank on top), 2 spaces, "2"
    assert rows[0] == "  ██  " + "  " + "██████" + "  " + "  " + "  " + "██████"
    assert set("".join(rows)) <= {" ", "█"}


def test_stats_panel_has_clock_date_bars_sparklines():
    rows = joined(views.stats_panel(INFO, SNAP, [10.0, 40.0], [25.0, 25.0], NOW))
    assert rows[:5] == views.big_text("15:30:45")
    assert rows[6] == "Wednesday, 09 December 2026"
    cpu = next(r for r in rows if r.startswith("CPU"))
    assert " 40.0%" in cpu and "█" * 12 + "░" * 18 in cpu
    assert cpu.rstrip().endswith(views.livestats.sparkline([10.0, 40.0], 60).rstrip())
    assert any(r.strip() == "4.00 GiB / 16.00 GiB" for r in rows)
    assert any(r.startswith("UP") and "1 hour, 1 min" in r for r in rows)


def test_stats_panel_before_the_first_sample():
    rows = joined(views.stats_panel(INFO, None, [], [], NOW))
    assert rows[-1] == "reading /proc ..."


def test_layout_keeps_the_logo_fixed_and_centres_the_frame():
    panels = [views.card_panel(INFO), views.hardware_panel(INFO),
              views.stats_panel(INFO, SNAP, [], [], NOW)]
    lay = views.Layout.fit(382, 84, INFO, panels)
    logo_w = max(sum(len(t) for t, _ in r) for r in LOGO)
    assert lay.panel_col == logo_w + views.GAP
    width = lay.panel_col + max(views.panel_size(p)[0] for p in panels)
    assert lay.col0 == (382 - width) // 2
    grids = [lay.grid(INFO, p) for p in panels]
    logo_cells = {pos for pos, (_, c) in grids[0].items() if pos[1] < lay.col0 + logo_w}
    for g in grids[1:]:
        assert {pos for pos in g if pos[1] < lay.col0 + logo_w} == logo_cells
    assert all(ch != " " for g in grids for ch, _ in g.values())


def test_layout_on_a_screen_smaller_than_the_frame_starts_at_zero():
    lay = views.Layout.fit(10, 5, INFO, [views.card_panel(INFO)])
    assert (lay.col0, lay.row0) == (0, 0)


def test_bars_and_sparklines_are_marked_instant_text_is_not():
    panel = views.stats_panel(INFO, SNAP, [10.0] * 60, [25.0] * 60, NOW)
    lay = views.Layout.fit(382, 84, INFO, [panel])
    instant = lay.instant(panel)
    grid = lay.grid(INFO, panel)
    cpu_row = next(r for r, row in enumerate(panel) if row and row[0][1] == "CPU")
    y = lay.row0 + cpu_row
    x = lay.col0 + lay.panel_col
    assert (y, x + 5) in instant                                  # bar start
    assert (y, x + 5 + views.BAR_WIDTH + 9) in instant            # sparkline start
    assert (y, x) not in instant                                  # the label
    assert not any(pos[0] < lay.row0 + 5 for pos in instant)      # the clock always scrambles
    assert instant & set(grid)                                    # instant cells are drawn cells
