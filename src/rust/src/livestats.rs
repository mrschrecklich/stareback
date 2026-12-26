//! Live system figures read from /proc, plus the text widgets that show them. Parsers take the
//! file's text, so tests feed literal strings; `LiveStats::sample` is the only part that touches
//! the filesystem.
use std::collections::VecDeque;
use std::fs::File;
use std::os::unix::fs::FileExt;

use crate::grid::{len, round};

const SPARK: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
pub const HISTORY: usize = 60;

/// (idle, total) jiffies of the aggregate `cpu` line of /proc/stat.
pub fn parse_proc_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find_map(|l| l.strip_prefix("cpu "))?;
    let nums: Vec<u64> = line.split_whitespace().map_while(|n| n.parse().ok()).collect();
    let idle = nums.get(3)? + nums.get(4).unwrap_or(&0); // idle + iowait
    // guest and guest_nice are already counted in user and nice
    Some((idle, nums.iter().take(8).sum()))
}

/// Busy share between two /proc/stat samples, in percent.
pub fn cpu_percent(prev: (u64, u64), cur: (u64, u64)) -> f64 {
    let idle = cur.0 as f64 - prev.0 as f64;
    let total = cur.1 as f64 - prev.1 as f64;
    if total <= 0.0 {
        return 0.0;
    }
    (100.0 * (total - idle) / total).clamp(0.0, 100.0)
}

/// (used, total) in KiB, with used = MemTotal - MemAvailable (as fastfetch does).
pub fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let find = |key: &str| -> Option<u64> {
        let rest = text.lines().find_map(|l| l.strip_prefix(key))?;
        rest.split_whitespace().next()?.parse().ok()
    };
    let total = find("MemTotal:")?;
    Some((total.saturating_sub(find("MemAvailable:").unwrap_or(0)), total))
}

pub fn parse_uptime(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

pub fn parse_loadavg(text: &str) -> Option<[f64; 3]> {
    let mut it = text.split_whitespace().map(|v| v.parse().ok());
    Some([it.next()??, it.next()??, it.next()??])
}

/// fastfetch's style: '3 days, 4 hours, 5 mins'; zero parts are left out.
pub fn format_uptime(seconds: f64) -> String {
    let s = seconds as i64;
    let mut parts = Vec::new();
    for (n, word) in [(s / 86400, "day"), (s % 86400 / 3600, "hour"), (s % 3600 / 60, "min")] {
        if n != 0 || (word == "min" && parts.is_empty()) {
            parts.push(format!("{n} {word}{}", if n == 1 { "" } else { "s" }));
        }
    }
    parts.join(", ")
}

pub fn format_gib(kib: u64) -> String {
    format!("{:.2} GiB", kib as f64 / 1048576.0)
}

/// A filled/empty block bar of exactly `width` cells.
pub fn bar(fraction: f64, width: i32) -> String {
    let filled = round(fraction.clamp(0.0, 1.0) * width as f64) as usize;
    "█".repeat(filled) + &"░".repeat(width as usize - filled)
}

/// The last `width` values as block characters, scaled 0..100; right-padded with spaces, so a
/// short history starts next to whatever precedes it.
pub fn sparkline(values: &[f64], width: usize) -> String {
    let tail = &values[values.len().saturating_sub(width)..];
    let mut out: String = tail
        .iter()
        .map(|v| SPARK[(((v / 100.0).clamp(0.0, 1.0) * 8.0) as usize).min(7)])
        .collect();
    let pad = width - len(&out) as usize;
    out.extend(std::iter::repeat_n(' ', pad));
    out
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    pub cpu: f64,
    pub mem_used_kib: u64,
    pub mem_total_kib: u64,
    pub uptime_s: f64,
    pub load: [f64; 3],
}

impl Snapshot {
    pub fn mem_share(&self) -> f64 {
        if self.mem_total_kib == 0 {
            return 0.0;
        }
        self.mem_used_kib as f64 / self.mem_total_kib as f64
    }
}

/// Samples /proc on demand and keeps a short history for sparklines. The files stay open: reading
/// one again from its start gives new figures.
#[derive(Default)]
pub struct LiveStats {
    files: [Option<File>; 4],
    buf: Vec<u8>,
    pub cpu_hist: VecDeque<f64>,
    pub mem_hist: VecDeque<f64>,
    prev: Option<(u64, u64)>,
    pub last: Option<Snapshot>,
}

impl LiveStats {
    fn read<T>(&mut self, i: usize, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        const NAMES: [&str; 4] = ["/proc/stat", "/proc/meminfo", "/proc/uptime", "/proc/loadavg"];
        if self.files[i].is_none() {
            self.files[i] = File::open(NAMES[i]).ok();
        }
        // one read is enough: what is wanted stands at the start of each file
        self.buf.resize(4096, 0);
        let n = self.files[i].as_ref()?.read_at(&mut self.buf, 0).ok()?;
        parse(&String::from_utf8_lossy(&self.buf[..n]))
    }

    pub fn sample(&mut self) -> Option<Snapshot> {
        let stat = self.read(0, parse_proc_stat)?;
        let cpu = self.prev.map_or(0.0, |prev| cpu_percent(prev, stat));
        self.prev = Some(stat);
        let (used, total) = self.read(1, parse_meminfo)?;
        let snap = Snapshot {
            cpu,
            mem_used_kib: used,
            mem_total_kib: total,
            uptime_s: self.read(2, parse_uptime)?,
            load: self.read(3, parse_loadavg)?,
        };
        for (hist, v) in [(&mut self.cpu_hist, cpu), (&mut self.mem_hist, 100.0 * snap.mem_share())] {
            if hist.len() == HISTORY {
                hist.pop_front();
            }
            hist.push_back(v);
        }
        self.last = Some(snap);
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_files_are_understood() {
        let a = parse_proc_stat("cpu  10 0 10 70 10 0 0 0 5 5\ncpu0 1 2 3 4\n").unwrap();
        assert_eq!(a, (80, 100));
        assert_eq!(cpu_percent(a, (130, 200)), 50.0);
        assert_eq!(cpu_percent(a, a), 0.0);
        assert_eq!(parse_meminfo("MemTotal: 100 kB\nMemFree: 1 kB\nMemAvailable: 40 kB\n"), Some((60, 100)));
        assert_eq!(parse_loadavg("0.10 0.20 0.30 1/2 3"), Some([0.1, 0.2, 0.3]));
        assert!(parse_proc_stat("").is_none() && parse_uptime("").is_none());
    }

    #[test]
    fn a_sample_reads_this_pc() {
        let mut s = LiveStats::default();
        s.sample().unwrap();
        let snap = s.sample().unwrap();
        assert!(snap.mem_total_kib > 1000 && snap.uptime_s > 0.0 && s.cpu_hist.len() == 2);
    }
}
