//! Monitors, the session type and fitting the text to a monitor.
//!
//! A window can sit at desktop level only on X11: a Wayland client cannot place itself there, so
//! on Wayland the program says so and stops instead of opening a normal window.
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::ConnectionExt as _;

// the share of the monitor the content may fill when the font size is automatic; where that
// would make cells smaller than MIN_CELL, the share grows just enough, up to FILL_MAX (the
// reasons are in display.py)
const FILL: (f64, f64) = (0.45, 0.4);
const FILL_MAX: (f64, f64) = (0.95, 0.9);
const MIN_CELL: (i32, i32) = (8, 16);

#[derive(Clone, PartialEq, Debug)]
pub struct Monitor {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

/// The monitors as `xrandr --listmonitors` shows them, asked from the X server itself.
pub fn list_monitors(conn: &impl Connection, root: u32) -> Result<Vec<Monitor>, Box<dyn std::error::Error>> {
    let mut out = Vec::new();
    for m in conn.randr_get_monitors(root, true)?.reply()?.monitors {
        out.push(Monitor {
            name: String::from_utf8_lossy(&conn.get_atom_name(m.name)?.reply()?.name).into_owned(),
            x: m.x.into(),
            y: m.y.into(),
            width: m.width.into(),
            height: m.height.into(),
            primary: m.primary,
        });
    }
    Ok(out)
}

/// `primary` (or empty): the primary monitor, else the first; otherwise by name.
pub fn pick_monitor(monitors: &[Monitor], name: &str) -> Result<Monitor, String> {
    let first = monitors.first().ok_or("the X server lists no monitors")?;
    if name.is_empty() || name == "primary" {
        return Ok(monitors.iter().find(|m| m.primary).unwrap_or(first).clone());
    }
    monitors.iter().find(|m| m.name == name).cloned().ok_or_else(|| {
        let names: Vec<&str> = monitors.iter().map(|m| m.name.as_str()).collect();
        format!("monitor '{name}' not found (connected: {}; or use primary)", names.join(", "))
    })
}

/// Why the background cannot run in this session, or None if it can.
pub fn session_problem(env: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    if env("XDG_SESSION_TYPE").is_some_and(|t| t.eq_ignore_ascii_case("wayland")) {
        return Some(
            "this is a Wayland session; stareback needs X11, because a Wayland program cannot place a \
             window at desktop level. Choose an X11 session at login (for GNOME: \"Ubuntu on Xorg\" or \
             \"GNOME on Xorg\").",
        );
    }
    if env("DISPLAY").is_none_or(|d| d.is_empty()) {
        return Some("no X display (DISPLAY is not set); start it from a desktop session.");
    }
    None
}

/// The font size from 6 to 48 with the biggest cell at which `cols` x `rows` cells fit in a share
/// of `width` x `height` pixels (on a tie the smaller size); 6 if nothing fits. `measure` gives a
/// size's cell in pixels, which need not grow with the size.
pub fn fit_font_size(cols: i32, rows: i32, width: i32, height: i32, mut measure: impl FnMut(i32) -> (i32, i32)) -> i32 {
    let (w, h) = (width as f64, height as f64);
    let bw = (w * FILL_MAX.0).min((w * FILL.0).max((cols * MIN_CELL.0) as f64));
    let bh = (h * FILL_MAX.1).min((h * FILL.1).max((rows * MIN_CELL.1) as f64));
    let mut best = (0, -6);
    for size in 6..=48 {
        let (cw, ch) = measure(size);
        if (cols * cw) as f64 <= bw && (rows * ch) as f64 <= bh {
            best = best.max((cw * ch, -size));
        }
    }
    -best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_are_picked_by_name_or_primary() {
        let m = |name: &str, primary| Monitor { name: name.into(), x: 0, y: 0, width: 1, height: 1, primary };
        let all = [m("DP-1", false), m("DP-2", true)];
        assert_eq!(pick_monitor(&all, "primary").unwrap().name, "DP-2");
        assert_eq!(pick_monitor(&all[..1], "").unwrap().name, "DP-1");
        assert!(pick_monitor(&all, "HDMI").unwrap_err().contains("DP-1, DP-2"));
        assert!(pick_monitor(&[], "primary").is_err());
    }

    #[test]
    fn the_biggest_cell_that_fits_wins_and_a_tie_goes_to_the_smaller_size() {
        let cell = |s: i32| (s, 2 * s);
        assert_eq!(fit_font_size(100, 30, 3440, 1440, cell), 9);
        assert_eq!(fit_font_size(100, 30, 3440, 1440, |s| (s.min(8), 2 * s.min(8))), 8);
        assert_eq!(fit_font_size(1000, 30, 640, 480, cell), 6);
    }

    #[test]
    fn wayland_and_no_display_are_refused() {
        let env = |t: &'static str, d: &'static str| {
            move |k: &str| Some(if k == "DISPLAY" { d } else { t }.to_string())
        };
        assert!(session_problem(env("Wayland", ":0")).unwrap().contains("Wayland"));
        assert!(session_problem(env("x11", "")).is_some());
        assert!(session_problem(env("x11", ":0")).is_none());
    }
}
