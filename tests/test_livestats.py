from stareback import livestats

STAT_A = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n"
STAT_B = "cpu  160 0 70 900 70 0 0 0 0 0\ncpu0 1 2 3 4\n"
MEMINFO = "MemTotal:       16284396 kB\nMemFree:         1000000 kB\nMemAvailable:   12446884 kB\n"


def test_cpu_percent_from_two_samples():
    a, b = livestats.parse_proc_stat(STAT_A), livestats.parse_proc_stat(STAT_B)
    assert a == (850, 1000) and b == (970, 1200)
    # 200 jiffies passed, 120 of them idle or iowait -> 40 % busy
    assert livestats.cpu_percent(a, b) == 40.0
    assert livestats.cpu_percent(b, b) == 0.0


def test_meminfo_used_is_total_minus_available():
    used, total = livestats.parse_meminfo(MEMINFO)
    assert (used, total) == (16284396 - 12446884, 16284396)
    assert livestats.format_gib(total) == "15.53 GiB"


def test_uptime_and_loadavg():
    assert livestats.parse_uptime("170590.12 2000000.00\n") == 170590.12
    assert livestats.parse_loadavg("0.52 0.40 0.33 1/900 12345\n") == (0.52, 0.40, 0.33)


def test_format_uptime_matches_fastfetch_wording():
    assert livestats.format_uptime(170590) == "1 day, 23 hours, 23 mins"
    assert livestats.format_uptime(3600) == "1 hour"
    assert livestats.format_uptime(61) == "1 min"
    assert livestats.format_uptime(5) == "0 mins"


def test_bar_is_exact_width_and_clamped():
    assert livestats.bar(0.5, 10) == "█" * 5 + "░" * 5
    assert livestats.bar(1.7, 4) == "████"
    assert livestats.bar(-1, 4) == "░░░░"


def test_sparkline_pads_right_and_scales():
    assert livestats.sparkline([0, 100], 4) == "▁█  "
    assert livestats.sparkline(list(range(0, 100, 10)), 3) == "▆▇█"   # last 3: 70, 80, 90
    assert len(livestats.sparkline([50] * 99, 32)) == 32


def test_livestats_sample_reads_a_proc_tree(tmp_path):
    (tmp_path / "stat").write_text(STAT_A)
    (tmp_path / "meminfo").write_text(MEMINFO)
    (tmp_path / "uptime").write_text("100.0 0\n")
    (tmp_path / "loadavg").write_text("1.00 0.50 0.25 1/1 1\n")
    ls = livestats.LiveStats(history=3, proc=tmp_path)
    assert ls.sample().cpu == 0.0                   # first sample has nothing to compare with
    (tmp_path / "stat").write_text(STAT_B)
    assert ls.sample().cpu == 40.0
    assert list(ls.cpu_hist) == [0.0, 40.0]
