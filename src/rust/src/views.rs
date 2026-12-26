//! The views the morph rotates between: fastfetch card, hardware, live stats.
//!
//! Each view is a panel (rows of pieces) drawn right of the distro logo. `Layout` puts the logo at
//! the same place for every view, so only the panel morphs, and centres the whole frame on the
//! screen using the largest panel. Nothing here reads a clock or /proc.
use crate::grid::{hex, len, round, Colour, Grid, Pos};
use crate::livestats::{self, format_gib, format_uptime, Snapshot};
use crate::schedule::Wall;
use crate::sysinfo::{Info, BASE, BRIGHT, DEFAULT_FG};

/// Text at `dx` cells from the panel's left edge. `instant`: it changes without scrambling.
#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub dx: i32,
    pub text: String,
    pub colour: Colour,
    pub instant: bool,
}

pub type Panel = Vec<Vec<Piece>>;

pub fn piece(dx: i32, text: impl Into<String>, colour: Colour) -> Piece {
    Piece { dx, text: text.into(), colour, instant: false }
}

const GAP: i32 = 3;
pub const FG: Colour = DEFAULT_FG;
const DIM: Colour = hex("#3a3f4b");
const BAR_WIDTH: i32 = 30;
const SPARK_WIDTH: i32 = 60; // one sample a second: the last minute
const HARDWARE_KEYS: [&str; 8] = ["Host", "CPU", "GPU", "Memory", "Swap", "Disk", "Display", "Battery"];

/// The first `(NN%)` fastfetch prints in a value, as a fraction.
pub fn percent(value: &str) -> Option<f64> {
    value.match_indices('(').find_map(|(i, _)| {
        let inner = &value[i + 1..value[i..].find("%)")? + i];
        let plain = inner.bytes().all(|b| b.is_ascii_digit() || b == b'.');
        let digits = inner.starts_with(|c: char| c.is_ascii_digit()) && inner.ends_with(|c: char| c.is_ascii_digit());
        (plain && digits).then(|| inner.parse().ok())?.map(|v: f64| v / 100.0)
    })
}

fn bar_pieces(dx: i32, fraction: f64, width: i32, colour: Colour) -> Vec<Piece> {
    let filled = round(fraction.clamp(0.0, 1.0) * width as f64);
    let part = |dx, ch: &str, n: i32, colour| Piece { dx, text: ch.repeat(n as usize), colour, instant: true };
    let mut out = Vec::new();
    if filled > 0 {
        out.push(part(dx, "█", filled, colour));
    }
    if width > filled {
        out.push(part(dx + filled, "░", width - filled, DIM));
    }
    out
}

// block digits for the clock: 3x5 pixels, each pixel two cells wide
fn digit(ch: char) -> [&'static str; 5] {
    match ch {
        '0' => ["###", "# #", "# #", "# #", "###"],
        '1' => [" # ", "## ", " # ", " # ", "###"],
        '2' => ["###", "  #", "###", "#  ", "###"],
        '3' => ["###", "  #", "###", "  #", "###"],
        '4' => ["# #", "# #", "###", "  #", "  #"],
        '5' => ["###", "#  ", "###", "  #", "###"],
        '6' => ["###", "#  ", "###", "# #", "###"],
        '7' => ["###", "  #", "  #", "  #", "  #"],
        '8' => ["###", "# #", "###", "# #", "###"],
        '9' => ["###", "# #", "###", "  #", "###"],
        _ => [" ", "#", " ", "#", " "],
    }
}

/// `text` (digits and colons) as five rows of block characters.
pub fn big_text(text: &str) -> Vec<String> {
    let row = |r: usize| {
        let digits: Vec<String> =
            text.chars().map(|ch| digit(ch)[r].replace(' ', "  ").replace('#', "██")).collect();
        digits.join("  ")
    };
    (0..5).map(row).collect()
}

// --- panels -------------------------------------------------------------------------------------

/// fastfetch's own layout: title, separator, every `Key: Value` line, the colour palette.
pub fn card_panel(info: &Info) -> Panel {
    let mut rows = Vec::new();
    if !info.title.is_empty() {
        rows.push(match info.title.split_once('@') {
            Some((user, host)) => vec![
                piece(0, user, info.accent),
                piece(len(user), "@", FG),
                piece(len(user) + 1, host, info.accent),
            ],
            None => vec![piece(0, info.title.as_str(), info.accent)],
        });
        rows.push(vec![piece(0, "-".repeat(len(&info.title) as usize), FG)]);
    }
    for (key, value) in &info.lines {
        rows.push(vec![piece(0, key.as_str(), info.accent), piece(len(key), format!(": {value}"), FG)]);
    }
    rows.push(vec![]);
    for palette in [BASE, BRIGHT] {
        rows.push(palette.iter().enumerate().map(|(i, c)| piece(3 * i as i32, "███", *c)).collect());
    }
    rows
}

/// The hardware lines, keys aligned; Memory, Swap and Disk get a bar from fastfetch's %.
pub fn hardware_panel(info: &Info) -> Panel {
    let lines: Vec<_> = info.lines.iter().filter(|(k, _)| HARDWARE_KEYS.iter().any(|h| k.starts_with(h))).collect();
    let key_w = lines.iter().map(|(k, _)| len(k)).max().unwrap_or(0) + 2;
    let mut rows = vec![vec![piece(0, "Hardware", info.accent)], vec![piece(0, "-".repeat(8), FG)]];
    for (key, value) in lines {
        rows.push(vec![piece(0, key.as_str(), info.accent), piece(key_w, value.as_str(), FG)]);
        if let Some(share) = percent(value) {
            rows.push(bar_pieces(key_w, share, BAR_WIDTH, info.accent));
        }
    }
    rows
}

/// A block-digit clock, the date, CPU and memory bars with one-minute sparklines, load, uptime.
pub fn stats_panel(info: &Info, snap: Option<&Snapshot>, cpu_hist: &[f64], mem_hist: &[f64], now: &Wall) -> Panel {
    let acc = info.accent;
    let mut rows: Panel = big_text(&now.strftime("%H:%M:%S")).into_iter().map(|l| vec![piece(0, l, FG)]).collect();
    rows.extend([vec![], vec![piece(0, now.strftime("%A, %d %B %Y"), acc)], vec![]]);
    let Some(snap) = snap else {
        rows.push(vec![piece(0, "reading /proc ...", FG)]);
        return rows;
    };
    let mem = snap.mem_share();
    for (label, share, hist, colour) in
        [("CPU", snap.cpu / 100.0, cpu_hist, BRIGHT[2]), ("MEM", mem, mem_hist, BRIGHT[4])]
    {
        let mut row = vec![piece(0, label, acc)];
        row.extend(bar_pieces(5, share, BAR_WIDTH, acc));
        row.push(piece(6 + BAR_WIDTH, format!("{:5.1}%", 100.0 * share), FG));
        let spark = livestats::sparkline(hist, SPARK_WIDTH as usize);
        row.push(Piece { instant: true, ..piece(5 + BAR_WIDTH + 9, spark, colour) });
        rows.push(row);
        rows.push(if label == "MEM" {
            vec![piece(5, format!("{} / {}", format_gib(snap.mem_used_kib), format_gib(snap.mem_total_kib)), FG)]
        } else {
            vec![]
        });
    }
    let load = snap.load.map(|v| format!("{v:.2}")).join("  ");
    rows.push(vec![piece(0, "LOAD", acc), piece(5, load, FG)]);
    rows.push(vec![piece(0, "UP", acc), piece(5, format_uptime(snap.uptime_s), FG)]);
    rows
}

pub fn panel_size(panel: &Panel) -> (i32, i32) {
    let width = panel.iter().flatten().map(|p| p.dx + len(&p.text)).max().unwrap_or(0);
    (width, panel.len() as i32)
}

const EYE_MIN_BOX: (i32, i32) = (32, 15); // the eye's box when the logo is smaller (cols, rows)

/// Cells (width, height) the logo takes; with the eye at least EYE_MIN_BOX, so a small logo still
/// leaves the eye room to be an eye.
pub fn logo_box(info: &Info, eye: bool) -> (i32, i32) {
    let w = info.logo.iter().map(|row| row.iter().map(|(t, _)| len(t)).sum()).max().unwrap_or(0);
    let h = info.logo.len() as i32;
    if eye {
        return (w.max(EYE_MIN_BOX.0), h.max(EYE_MIN_BOX.1));
    }
    (w, h)
}

/// Cells the logo box and the widest panel take together, as `Layout::fit` places them.
pub fn content_size(info: &Info, panels: &[Panel], eye: bool) -> (i32, i32) {
    let (logo_w, logo_h) = logo_box(info, eye);
    let sizes: Vec<_> = panels.iter().map(panel_size).collect();
    let w = sizes.iter().map(|s| s.0).max().unwrap_or(0);
    (logo_w + GAP + w, sizes.iter().map(|s| s.1).fold(logo_h, i32::max))
}

// --- layout -------------------------------------------------------------------------------------

/// Where the logo and the panels go: the logo fixed, the frame centred on the screen.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Layout {
    pub col0: i32,
    pub row0: i32,
    pub panel_col: i32,
}

impl Layout {
    pub fn fit(cols: i32, rows: i32, info: &Info, panels: &[Panel], eye: bool) -> Layout {
        let (width, height) = content_size(info, panels, eye);
        Layout {
            col0: ((cols - width).div_euclid(2)).max(0),
            row0: ((rows - height).div_euclid(2)).max(0),
            panel_col: logo_box(info, eye).0 + GAP,
        }
    }

    /// The cells of the logo (unless `logo` is false: the eye takes its place) plus `panel`, in
    /// screen coordinates; spaces are left out.
    pub fn grid(&self, info: &Info, panel: &Panel, logo: bool) -> Grid {
        let (w, h) = panel_size(panel);
        let mut g = Grid::with_room(self.row0, self.col0, h.max(info.logo.len() as i32), self.panel_col + w);
        for (r, row) in info.logo.iter().enumerate().filter(|_| logo) {
            let mut c = self.col0;
            for (text, colour) in row {
                for ch in text.chars() {
                    if ch != ' ' {
                        g.set((self.row0 + r as i32, c), ch, *colour);
                    }
                    c += 1;
                }
            }
        }
        for (r, p) in panel.iter().enumerate().flat_map(|(r, row)| row.iter().map(move |p| (r as i32, p))) {
            for (c, ch) in (self.col0 + self.panel_col + p.dx..).zip(p.text.chars()) {
                if ch != ' ' {
                    g.set((self.row0 + r, c), ch, p.colour);
                }
            }
        }
        g
    }

    /// Whether `pos` is in a piece marked instant (bars, sparklines), blanks included, so a
    /// shrinking bar or a shifting sparkline clears without scrambling.
    pub fn is_instant(&self, panel: &Panel, pos: Pos) -> bool {
        let row = usize::try_from(pos.0 - self.row0).ok().and_then(|r| panel.get(r));
        let x = pos.1 - self.col0 - self.panel_col;
        row.is_some_and(|row| row.iter().any(|p| p.instant && p.dx <= x && x < p.dx + len(&p.text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percents_are_found() {
        assert_eq!(percent("3.61 GiB / 15.53 GiB (23%)"), Some(0.23));
        assert_eq!(percent("(x) y (82.5%) - ext4"), Some(0.825));
        assert_eq!(percent("MB-1234 (1.0)"), None);
        assert_eq!(percent("(%)"), None);
    }
}
