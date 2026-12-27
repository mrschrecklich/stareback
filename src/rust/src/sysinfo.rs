//! What fastfetch shows: the title, the `Key: Value` lines, and the coloured distro logo.
//!
//! fastfetch is run as a subprocess; its text output is parsed, so the wording is exactly
//! fastfetch's own. Without fastfetch a small /etc/os-release + /proc fallback is used.
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use crate::grid::{hex, Colour};
use crate::livestats;

// xterm's default palette; bold switches 30-37 to the bright row, as terminals do
pub const BASE: [Colour; 8] = [
    hex("#2e3436"), hex("#cc0000"), hex("#4e9a06"), hex("#c4a000"),
    hex("#3465a4"), hex("#75507b"), hex("#06989a"), hex("#d3d7cf"),
];
pub const BRIGHT: [Colour; 8] = [
    hex("#555753"), hex("#ef2929"), hex("#8ae234"), hex("#fce94f"),
    hex("#729fcf"), hex("#ad7fa8"), hex("#34e2e2"), hex("#eeeeec"),
];
pub const DEFAULT_FG: Colour = hex("#d0d0d0");

pub type LogoRow = Vec<(String, Colour)>;

#[derive(Clone, PartialEq, Debug)]
pub struct Info {
    pub title: String,
    pub lines: Vec<(String, String)>, // (key, value) in fastfetch's order
    pub logo: Vec<LogoRow>,
    pub accent: Colour, // the logo's main colour, used for keys like fastfetch does
}

fn xterm256(n: u32) -> Colour {
    match n {
        0..=7 => BASE[n as usize],
        8..=15 => BRIGHT[n as usize - 8],
        16..=231 => {
            let step = |k: u32| [0, 95, 135, 175, 215, 255][(k % 6) as usize];
            let n = n - 16;
            Colour::rgb(step(n / 36), step(n / 6), step(n))
        }
        _ => {
            let v = 8 + 10 * (n.min(255) - 232);
            Colour::rgb(v, v, v)
        }
    }
}

/// The next `ESC [ digits m` in `text`: (where it starts, where it ends, its codes).
fn next_sgr(text: &str) -> Option<(usize, usize, &str)> {
    let mut from = 0;
    while let Some(i) = text[from..].find("\x1b[") {
        let start = from + i;
        let body = &text[start + 2..];
        let n = body.bytes().take_while(|b| b.is_ascii_digit() || *b == b';').count();
        if body[n..].starts_with('m') {
            return Some((start, start + 2 + n + 1, &body[..n]));
        }
        from = start + 2;
    }
    None
}

pub fn strip_ansi(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some((a, b, _)) = next_sgr(rest) {
        out.push_str(&rest[..a]);
        rest = &rest[b..];
    }
    out + rest
}

/// Split ANSI-coloured text into rows of (text, colour) segments. The colour carries across
/// lines, as in a terminal; neighbours of one colour are merged; trailing blank rows are dropped.
pub fn parse_ansi(text: &str) -> Vec<LogoRow> {
    let mut rows: Vec<LogoRow> = Vec::new();
    let mut index: Option<usize> = None; // 0-7 for the basic colours, so bold can brighten them
    let mut direct: Option<Colour> = None; // 256-colour or truecolor
    let mut bold = false;
    for raw in text.split('\n') {
        let mut row: LogoRow = Vec::new();
        let mut rest = raw;
        loop {
            let sgr = next_sgr(rest);
            let part = &rest[..sgr.map_or(rest.len(), |s| s.0)];
            if !part.is_empty() {
                let colour = direct
                    .or(index.map(|i| if bold { BRIGHT[i] } else { BASE[i] }))
                    .unwrap_or(DEFAULT_FG);
                match row.last_mut() {
                    Some(last) if last.1 == colour => last.0.push_str(part),
                    _ => row.push((part.to_string(), colour)),
                }
            }
            let Some((_, end, codes)) = sgr else { break };
            rest = &rest[end..];
            let codes: Vec<u32> = codes.split(';').map(|c| c.parse().unwrap_or(0)).collect();
            let mut i = 0;
            while i < codes.len() {
                match codes[i] {
                    0 => (index, direct, bold) = (None, None, false),
                    1 => bold = true,
                    22 => bold = false,
                    c @ 30..=37 => (index, direct) = (Some(c as usize - 30), None),
                    c @ 90..=97 => (index, direct) = (None, Some(BRIGHT[c as usize - 90])),
                    39 => (index, direct) = (None, None),
                    38 if codes.get(i + 1) == Some(&5) && i + 2 < codes.len() => {
                        (index, direct) = (None, Some(xterm256(codes[i + 2])));
                        i += 2;
                    }
                    38 if codes.get(i + 1) == Some(&2) && i + 4 < codes.len() => {
                        (index, direct) = (None, Some(Colour::rgb(codes[i + 2], codes[i + 3], codes[i + 4])));
                        i += 4;
                    }
                    _ => {}
                }
                i += 1;
            }
        }
        rows.push(row);
    }
    while rows.last().is_some_and(|row| row.iter().all(|(t, _)| t.trim().is_empty())) {
        rows.pop();
    }
    rows
}

/// Parse `fastfetch --logo none --pipe true`: a title, a dashed separator, `Key: Value` lines. The
/// colour-block rows at the end (escape codes only) are skipped; the renderer draws its own.
pub fn parse_info(text: &str) -> (String, Vec<(String, String)>) {
    let (mut title, mut lines) = (String::new(), Vec::new());
    for raw in text.lines() {
        let line = strip_ansi(raw);
        let line = line.trim_end();
        if line.trim().chars().all(|c| c == '-') {
            continue; // blank or the separator
        }
        match line.split_once(": ") {
            Some((key, value)) => lines.push((key.to_string(), value.to_string())),
            None if title.is_empty() && lines.is_empty() => title = line.to_string(),
            None => {}
        }
    }
    (title, lines)
}

/// The colour covering the most non-blank logo characters (the first of equals).
pub fn dominant_colour(logo: &[LogoRow]) -> Colour {
    let mut count: Vec<(Colour, usize)> = Vec::new();
    for (text, colour) in logo.iter().flatten() {
        let n = text.chars().filter(|c| *c != ' ').count();
        match count.iter_mut().find(|(c, _)| c == colour) {
            Some(e) => e.1 += n,
            None => count.push((*colour, n)),
        }
    }
    count.iter().rev().max_by_key(|(_, n)| *n).map_or(BRIGHT[6], |(c, _)| *c)
}

fn is_executable(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| is_executable(p))
}

fn quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\"'\"'"))
}

/// Run fastfetch from the user's login shell, so its `Shell:` line names that shell and not this
/// program. The trailing `; true` stops the shell from exec-ing fastfetch in its place.
fn run(binary: &str, args: &[&str]) -> Result<String, String> {
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty());
    let shell = shell.or_else(|| which("bash").map(|p| p.display().to_string())).unwrap_or("/bin/sh".into());
    let line: Vec<String> = std::iter::once(&binary).chain(args).map(|a| quote(a)).collect();
    // its own process group, so a timeout kills fastfetch too and not just the shell
    let mut child = Command::new(shell)
        .args(["-c", &format!("{}; true", line.join(" "))])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::channel();
    let mut out = child.stdout.take().ok_or("no output")?;
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let got = rx.recv_timeout(Duration::from_secs(10));
    if got.is_err() {
        // SAFETY: a plain call; the child is not reaped yet, so the group is still its own
        unsafe { libc::killpg(child.id() as i32, libc::SIGKILL) };
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&got.map_err(|_| "it took longer than 10 seconds")?).into_owned();
    if !status.success() || text.trim().is_empty() {
        return Err("fastfetch printed nothing".into());
    }
    Ok(text)
}

fn from_fastfetch(binary: &str, logo: &str, structure: &str) -> Result<Info, String> {
    let mut args = vec!["--logo", "none", "--pipe", "true"];
    if !structure.is_empty() {
        args.extend(["-s", structure]);
    }
    let (title, mut lines) = parse_info(&run(binary, &args)?);
    if structure.is_empty() {
        // a wallpaper has no terminal; fastfetch would name whatever launched it
        lines.retain(|(k, _)| k != "Terminal" && k != "Terminal Font");
    }
    let mut args = vec!["-s", "none", "--pipe", "false"];
    if !logo.is_empty() {
        args.extend(["--logo", logo]);
    }
    let logo = parse_ansi(&run(binary, &args)?);
    let accent = dominant_colour(&logo);
    Ok(Info { title, lines, logo, accent })
}

const FALLBACK_LOGO: [&str; 7] = [
    "   .--.   ", "  |o_o |  ", "  |:_/ |  ", " //   \\ \\ ", "(|     | )", "/'\\_   _/`\\", "\\___)=(___/",
];

/// Enough to draw something when fastfetch is missing or fails.
pub fn fallback() -> Info {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let trimmed = |p: &str| read(p).trim().to_string();
    let release = read("/etc/os-release");
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="));
    let name = name.map_or("Linux", |v| v.trim().trim_matches('"'));
    let mut lines = vec![
        ("OS".to_string(), format!("{name} {}", std::env::consts::ARCH)),
        ("Kernel".to_string(), format!("Linux {}", trimmed("/proc/sys/kernel/osrelease"))),
    ];
    if let Some(up) = livestats::parse_uptime(&read("/proc/uptime")) {
        lines.push(("Uptime".into(), livestats::format_uptime(up)));
    }
    if let Some((used, total)) = livestats::parse_meminfo(&read("/proc/meminfo")) {
        lines.push(("Memory".into(), format!("{} / {}", livestats::format_gib(used), livestats::format_gib(total))));
    }
    let user = std::env::var("USER").unwrap_or("user".into());
    Info {
        title: format!("{user}@{}", trimmed("/proc/sys/kernel/hostname")),
        lines,
        logo: FALLBACK_LOGO.iter().map(|row| vec![(row.to_string(), BRIGHT[3])]).collect(),
        accent: BRIGHT[3],
    }
}

/// `~/` at the start is the home folder: the settings file is read without a shell.
fn at_home(path: &str, home: Option<std::ffi::OsString>) -> PathBuf {
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => path.into(),
    }
}

/// `binary`, `logo` and `structure` as in the settings: empty means automatic.
pub fn collect(binary: &str, logo: &str, structure: &str) -> Info {
    let path = if binary.is_empty() {
        which("fastfetch")
    } else {
        Some(at_home(binary, std::env::var_os("HOME"))).filter(|p| is_executable(p))
    };
    match path {
        Some(path) => match from_fastfetch(&path.display().to_string(), logo, structure) {
            Ok(info) => return info,
            Err(e) => crate::say!("fastfetch failed ({e}); using the built-in fallback"),
        },
        None if !binary.is_empty() => {
            crate::say!("{binary} is not an executable; using the built-in fallback")
        }
        None => {}
    }
    fallback()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_carry_across_lines_and_merge() {
        let rows = parse_ansi("\x1b[1;31mab\x1b[1mc\n d\x1b[0me\x1b[38;5;196mf\x1b[38;2;1;2;3mg\n  \n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], [("abc".to_string(), BRIGHT[1])]);
        let colours: Vec<_> = rows[1].iter().map(|(_, c)| *c).collect();
        assert_eq!(colours, [BRIGHT[1], DEFAULT_FG, hex("#ff0000"), hex("#010203")]);
        assert_eq!(strip_ansi("\x1b[40m   \x1b[mx\x1b[2J"), "   x\x1b[2J");
    }

    #[test]
    fn a_tilde_is_the_home_folder() {
        let home = || Some("/home/nora".into());
        assert_eq!(at_home("~/bin/fastfetch", home()), PathBuf::from("/home/nora/bin/fastfetch"));
        for path in ["/usr/bin/fastfetch", "~nora/fastfetch", "bin/~/fastfetch"] {
            assert_eq!(at_home(path, home()), PathBuf::from(path));
        }
        assert_eq!(at_home("~/x", None), PathBuf::from("~/x"));
    }

    #[test]
    fn a_hanging_or_failing_fastfetch_gives_the_fallback() {
        assert!(run("/bin/false", &[]).is_err());
        assert_eq!(run("/bin/echo", &["it's", "a b"]).unwrap(), "it's a b\n");
        assert_eq!(collect("/no/such/file", "", "").accent, BRIGHT[3]);
        assert!(fallback().lines.len() >= 3);
    }
}
