//! What may be known about the window in front (`seen`, run inside the watching helper), and
//! today's totals (`Usage`, in the wallpaper).
//!
//! `seen` drops private browsing windows and the never-mention list; a window title goes no
//! further than that function, only the website or file named in it does. Keys and clicks made in
//! a dropped window still add to the day's two totals, which name no program.
use serde_json::{json, Value};

use crate::grid::head;

use super::state::State;

// words in a program's class name -> the kind of program the comments talk about
#[rustfmt::skip]
const KINDS: &[(&str, &[&str])] = &[
    ("browser", &["firefox", "chrome", "chromium", "brave", "vivaldi", "opera", "epiphany", "edge", "librewolf", "zen"]),
    ("files", &["nautilus", "nemo", "caja", "thunar", "dolphin", "pcmanfm"]),
    ("terminal", &["terminal", "terminator", "kitty", "alacritty", "konsole", "xterm", "tilix", "wezterm", "ghostty", "warp"]),
    ("editor", &["code", "codium", "jetbrains", "pycharm", "intellij", "sublime", "gedit", "emacs", "vim", "zed", "kate", "texteditor", "cursor", "android-studio"]),
    ("music", &["spotify", "rhythmbox", "audacious", "clementine", "strawberry", "lollypop"]),
    ("video", &["vlc", "mpv", "totem", "celluloid"]),
    ("chat", &["discord", "slack", "telegram", "telegramdesktop", "signal", "teams", "element", "whatsapp"]),
    ("mail", &["thunderbird", "evolution", "geary"]),
    ("games", &["steam", "lutris", "minecraft", "heroic"]),
    ("settings", &["stareback-settings"]),
    ("office", &["libreoffice", "soffice", "onlyoffice"]),
    ("ai", &["claude"]),
];
const PRIVATE: [&str; 8] = [
    "private browsing", "privater modus", "private window", "privates fenster", "inkognito", "incognito",
    "inprivate", "privat surfen",
];
// Firefox and its relatives end a normal window's title with their plain name and a private one's
// with more words, in the user's language ("Mozilla Firefox Privater Modus"). Chrome's Incognito
// windows look like any other, so no other browser's title is used.
const NORMAL: [&str; 4] = ["Mozilla Firefox", "Firefox", "LibreWolf", "Zen Browser"];
const BROWSERS: [&str; 10] = [
    "mozilla firefox", "firefox", "google chrome", "chromium", "brave", "vivaldi", "opera", "microsoft edge",
    "librewolf", "zen browser",
];

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '–' | '—')
}

/// Whether `word` stands in `low` (lower case) with no letter a-z on either side.
fn has_word(low: &str, word: &str) -> bool {
    low.match_indices(word).any(|(i, _)| {
        !low[..i].ends_with(|c: char| c.is_ascii_lowercase())
            && !low[i + word.len()..].starts_with(|c: char| c.is_ascii_lowercase())
    })
}

pub fn kind_of(app: &str) -> &'static str {
    let low = app.to_lowercase();
    if low.contains("stareback") {
        return "settings";
    }
    KINDS.iter().find(|(_, words)| words.iter().any(|w| has_word(&low, w))).map_or("", |k| k.0)
}

/// A browser whose private windows can be told by their title.
fn marks_private(app: &str) -> bool {
    let low = app.to_lowercase();
    low.contains("firefox") || low.contains("librewolf") || has_word(&low, "zen")
}

fn is_normal(title: &str) -> bool {
    NORMAL.iter().filter_map(|n| title.strip_suffix(n)).any(|before| {
        before.is_empty() || before.strip_suffix(' ').is_some_and(|b| b.ends_with(is_dash))
    })
}

/// The site a browser's title names: its last part, "Cats - YouTube". A title of one part names
/// the page, not the site, and is not used.
pub fn website(title: &str) -> String {
    let mut page = title;
    if let Some((i, sep)) = title.char_indices().rfind(|(_, c)| is_dash(*c) || *c == '|') {
        let after = title[i + sep.len_utf8()..].trim_start().to_lowercase();
        if BROWSERS.iter().any(|b| after.starts_with(b)) {
            page = &title[..i];
        }
    }
    let words: Vec<&str> = page.split_whitespace().collect();
    // a separator is a word of its own between two others
    let last = words.iter().rposition(|w| matches!(*w, "-" | "–" | "—" | "|" | "·" | "•"));
    match last {
        Some(i) if i > 0 && i + 1 < words.len() => head(&words[i + 1..].join(" "), 40).to_string(),
        _ => String::new(),
    }
}

/// The first thing in a title that looks like `name.ext`.
pub fn file_name(title: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    for run in title.split(|c: char| !(word(c) || ".+@()-".contains(c))) {
        for (i, _) in run.rmatch_indices('.').filter(|(i, _)| *i > 0) {
            let rest = &run[i + 1..];
            let n = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
            let letter = rest.starts_with(|c: char| c.is_ascii_alphabetic());
            if letter && n <= 8 && !rest[n..].starts_with(word) {
                return head(&run[..i + 1 + n], 40).to_string();
            }
        }
    }
    String::new()
}

pub fn never_words(text: &str) -> Vec<String> {
    text.split(',').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect()
}

/// What may be known of a window, all empty for a hidden one.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Seen {
    pub app: String,
    pub site: String,
    pub file: String,
}

pub fn seen(app: &str, title: &str, never: &[String], full: bool) -> Seen {
    let low = format!("{app} {title}").to_lowercase();
    let low_title = title.to_lowercase();
    if PRIVATE.iter().any(|w| low_title.contains(w)) || never.iter().any(|w| low.contains(w)) {
        return Seen::default();
    }
    let kind = kind_of(app);
    let marks = kind == "browser" && marks_private(app);
    if marks && !title.is_empty() && !is_normal(title) {
        return Seen::default();
    }
    let mut out = Seen { app: head(app, 60).to_string(), ..Seen::default() };
    if full && marks {
        out.site = website(title);
    } else if full && ["editor", "files", "office", "video"].contains(&kind) {
        out.file = file_name(title);
    }
    out
}

/// One line of the watching helper.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Report {
    pub keys: i64,
    pub clicks: i64,
    pub seen: Seen,
}

impl Report {
    pub fn to_json(&self) -> String {
        let s = &self.seen;
        json!({"keys": self.keys, "clicks": self.clicks, "app": s.app, "site": s.site, "file": s.file}).to_string()
    }

    /// None if it is no report; a strange value counts as nothing.
    pub fn parse(line: &[u8]) -> Option<Report> {
        let v: Value = serde_json::from_slice(line).ok()?;
        v.as_object()?;
        let count = |k: &str| v[k].as_i64().filter(|n| (0..100_000).contains(n)).unwrap_or(0);
        let text = |k: &str, n| head(v[k].as_str().unwrap_or(""), n).to_string();
        Some(Report {
            keys: count("keys"),
            clicks: count("clicks"),
            seen: Seen { app: text("app", 60), site: text("site", 40), file: text("file", 40) },
        })
    }
}

pub struct Usage {
    full: bool,
    never: Vec<String>,
    pub app: String,
    pub kind: &'static str,
    pub switched: Vec<f64>,  // when the program in front changed, last two minutes
    rate: Vec<(f64, i64)>,   // keys per report, for the last ten minutes
    pub site: String,
    pub file: String,
}

impl Usage {
    pub fn new(state: &mut State, never: &str, full: bool) -> Usage {
        let never = never_words(never);
        let u = Usage { full, never, app: String::new(), kind: "", switched: vec![], rate: vec![], site: String::new(), file: String::new() };
        state.apps.retain(|app, _| !u.hidden(&[app])); // put on the list since
        u
    }

    fn hidden(&self, texts: &[&str]) -> bool {
        texts.iter().any(|t| {
            let low = t.to_lowercase();
            self.never.iter().any(|w| low.contains(w))
        })
    }

    /// Take one line of the watcher; true if somebody was active.
    pub fn report(&mut self, r: &Report, state: &mut State, now: f64) -> bool {
        let t = &mut state.today;
        t.keys += r.keys;
        t.clicks += r.clicks;
        if r.keys > 0 {
            self.rate.push((now, r.keys));
        }
        self.rate.retain(|r| now - r.0 < 600.0);
        let hide = self.hidden(&[&r.seen.app, &r.seen.site, &r.seen.file]);
        let seen = if hide { Seen::default() } else { r.seen.clone() };
        if seen.app != self.app {
            if !seen.app.is_empty() && !self.app.is_empty() {
                t.switches += 1;
            }
            self.switched.push(now);
        }
        self.switched.retain(|s| now - s < 120.0);
        self.kind = kind_of(&seen.app);
        self.app = seen.app;
        (self.site, self.file) = if self.full { (seen.site, seen.file) } else { Default::default() };
        r.keys > 0 || r.clicks > 0
    }

    /// Time passed with the present program in front.
    pub fn spend(&self, state: &mut State, seconds: f64) {
        if !self.app.is_empty() {
            let s = state.apps.entry(self.app.clone()).or_insert(0.0);
            *s = ((*s + seconds) * 10.0).round() / 10.0;
        }
    }

    /// Keys a minute over the last `window` seconds (120 in most places).
    pub fn keys_per_minute(&self, now: f64, window: f64) -> f64 {
        let keys: i64 = self.rate.iter().filter(|r| now - r.0 < window).map(|r| r.1).sum();
        keys as f64 * 60.0 / window
    }

    /// Seconds today in programs of a kind.
    pub fn seconds_in(&self, state: &State, kind: &str) -> f64 {
        state.apps.iter().filter(|(app, _)| kind_of(app) == kind).map(|(_, s)| s).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Date;

    #[test]
    fn private_and_unmentionable_windows_are_not_seen() {
        let never = never_words("keepassxc, Diary");
        let gone = Seen::default();
        assert_eq!(seen("firefox", "x — Mozilla Firefox Privater Modus", &[], true), gone);
        assert_eq!(seen("firefox", "x — Mozilla Firefox Navigation privée", &[], true), gone);
        assert_eq!(seen("KeePassXC", "", &never, true), gone);
        assert_eq!(seen("gedit", "my diary.txt", &never, true), gone);
        assert_eq!(seen("firefox", "Cats - YouTube — Mozilla Firefox", &never, true).site, "YouTube");
        assert_eq!(seen("firefox", "Cats - YouTube — Mozilla Firefox", &never, false).site, "");
        assert_eq!(seen("Google-chrome", "Secret - Bank - Google Chrome", &never, true), Seen { app: "Google-chrome".into(), ..gone });
        assert_eq!(seen("code", "● main.rs - port - Visual Studio Code", &never, true).file, "main.rs");
    }

    #[test]
    fn a_title_of_one_part_names_no_site() {
        assert_eq!(website("A very private page title — Mozilla Firefox"), "");
        assert_eq!(website("Cats in boxes - YouTube — Mozilla Firefox"), "YouTube");
        assert_eq!(website("a | b · the site"), "the site");
        assert_eq!(website("well-known words"), "");
    }

    #[test]
    fn a_day_is_counted() {
        let mut state = State::load("/none/state.json".into(), Date::parse("2026-12-16").unwrap());
        state.apps.insert("bitwarden".into(), 5.0);
        let mut u = Usage::new(&mut state, "bitwarden", true);
        assert!(state.apps.is_empty());
        let report = |keys, app: &str| Report::parse(format!(r#"{{"keys": {keys}, "clicks": 1, "app": "{app}"}}"#).as_bytes()).unwrap();
        assert!(u.report(&report(60, "firefox"), &mut state, 1.0));
        u.spend(&mut state, 1.26);
        u.report(&report(-4, "bitwarden"), &mut state, 2.0);
        assert_eq!((u.app.as_str(), u.kind), ("", ""));
        u.report(&report(6, "firefox"), &mut state, 3.0);
        u.report(&report(0, "org.gnome.Nautilus"), &mut state, 4.0);
        assert_eq!((state.today.keys, state.today.clicks, state.today.switches, u.kind), (66, 4, 1, "files"));
        assert_eq!((state.apps["firefox"], u.seconds_in(&state, "browser")), (1.3, 1.3));
        assert_eq!(u.keys_per_minute(5.0, 120.0), 33.0);
        assert!(Report::parse(b"[1]").is_none() && Report::parse(b"x").is_none());
    }
}
