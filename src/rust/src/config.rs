//! The settings file, `$XDG_CONFIG_HOME/stareback/config.ini`, shared with the Python program
//! and its settings window. One table says each setting's kind and limits; the file and the
//! command line both set values with `Config::set`, so they accept the same ones.
use std::path::{Path, PathBuf};

use crate::grid::{hex, try_hex, Colour};
use crate::weird::{EYES, FACTS, LEVELS, PACKS, REAL_COLOURS, REAL_LIGHTS, TONES, WATCH};

pub const VIEWS: &[&str] = &["card", "hardware", "stats", "you"];
const SECTION: &str = "stareback";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Bool,
    Number(f64, f64),
    FontSize,
    Text,
    OptionalText, // may be empty: "automatic"
    Colour,
    OptionalColour,
    Views,
    Choice(&'static [&'static str]),
    Flags(&'static [&'static str]),
}

/// Settings there were once. A file that still has one is read without a word.
const GONE: &[&str] = &["language"];

pub const FIELDS: &[(&str, Kind, &str)] = &[
    ("monitor", Kind::Text, "monitor name from xrandr, or primary"),
    ("views", Kind::Views, "views to rotate through"),
    ("period", Kind::Number(5.0, 3600.0), "seconds per view"),
    ("eye", Kind::Bool, "the eye instead of the distro logo"),
    ("font", Kind::Text, "monospace font family"),
    ("font_size", Kind::FontSize, "points, or auto to fit the monitor"),
    ("bg", Kind::Colour, "background colour, #rrggbb"),
    ("accent", Kind::OptionalColour, "accent colour, #rrggbb (empty: the distro's)"),
    ("fps", Kind::Number(1.0, 60.0), "frame rate while text scrambles"),
    ("eye_fps", Kind::Number(1.0, 60.0), "frame rate while the eye moves"),
    ("info_refresh", Kind::Number(30.0, 86400.0), "seconds between fastfetch runs"),
    ("fastfetch", Kind::OptionalText, "path to fastfetch (empty: from PATH)"),
    ("logo", Kind::OptionalText, "fastfetch logo name (empty: your distro)"),
    ("structure", Kind::OptionalText, "fastfetch modules, e.g. title:separator:os:cpu"),
    // the weird part; as set here it does nothing
    ("weirdness", Kind::Choice(LEVELS), "how often odd things happen"),
    ("tone", Kind::Choice(TONES), "their flavour"),
    ("eyes", Kind::Choice(EYES), "how many eyes"),
    ("moods", Kind::Bool, "the eye may have moods"),
    ("glitches", Kind::Bool, "glitches may happen"),
    ("real_eyes", Kind::Bool, "the eye may turn real for a while"),
    ("real_colour", Kind::Choice(REAL_COLOURS), "the real eye's colour: auto, amber, blue, dark or black"),
    ("real_light", Kind::Choice(REAL_LIGHTS), "the light on it: auto (by the time of day), day, night or infrared"),
    ("messages", Kind::Bool, "messages may appear"),
    ("packs", Kind::Flags(PACKS), "references allowed (or none)"),
    ("facts", Kind::Choice(FACTS), "facts about you"),
    ("watch", Kind::Choice(WATCH), "count keys and clicks and see which program is in front (basic), and the website or file in its title too (full)"),
    ("never_mention", Kind::OptionalText, "programs and words Watch ignores, with commas between"),
];

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub monitor: String,
    pub views: Vec<&'static str>,
    pub period: f64,
    pub eye: bool,
    pub font: String,
    pub font_size: Option<i32>, // None: auto
    pub bg: Colour,
    pub accent: Option<Colour>, // None: the distro's
    pub fps: f64,
    pub eye_fps: f64,
    pub info_refresh: f64,
    pub fastfetch: String,
    pub logo: String,
    pub structure: String,
    pub weirdness: &'static str,
    pub tone: &'static str,
    pub eyes: &'static str,
    pub moods: bool,
    pub glitches: bool,
    pub real_eyes: bool,
    pub real_colour: &'static str,
    pub real_light: &'static str,
    pub messages: bool,
    pub packs: Vec<&'static str>,
    pub facts: &'static str,
    pub watch: &'static str,
    pub never_mention: String,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            monitor: "primary".into(),
            views: VIEWS[..3].to_vec(),
            period: 60.0,
            eye: true,
            font: "DejaVu Sans Mono".into(),
            font_size: None,
            bg: hex("#0b0e14"),
            accent: None,
            fps: 30.0,
            eye_fps: 20.0,
            info_refresh: 600.0,
            fastfetch: String::new(),
            logo: String::new(),
            structure: String::new(),
            weirdness: "off",
            tone: "mixed",
            eyes: "one",
            moods: true,
            glitches: true,
            real_eyes: true,
            real_colour: "auto",
            real_light: "auto",
            messages: true,
            packs: PACKS.to_vec(),
            facts: "mixed",
            watch: "off",
            never_mention: "keepassxc,bitwarden,1password".into(),
        }
    }
}

fn one_of(text: &str, options: &'static [&'static str]) -> Result<&'static str, String> {
    let low = text.to_lowercase();
    let found = options.iter().find(|o| **o == low).copied();
    found.ok_or_else(|| format!("expected {}", options.join(", ")))
}

fn names(text: &str) -> Vec<&str> {
    text.split(',').map(str::trim).filter(|n| !n.is_empty()).collect()
}

impl Config {
    /// Set `name` from its text; a short reason if the text is not a value for it.
    pub fn set(&mut self, name: &str, text: &str) -> Result<(), String> {
        let kind = FIELDS.iter().find(|f| f.0 == name).ok_or("unknown setting")?.1;
        let text = text.trim();
        match kind {
            Kind::Bool => {
                let v = match text.to_lowercase().as_str() {
                    "1" | "yes" | "true" | "on" => true,
                    "0" | "no" | "false" | "off" => false,
                    _ => return Err("expected yes or no".into()),
                };
                *match name {
                    "eye" => &mut self.eye,
                    "moods" => &mut self.moods,
                    "glitches" => &mut self.glitches,
                    "real_eyes" => &mut self.real_eyes,
                    _ => &mut self.messages,
                } = v;
            }
            Kind::Number(low, high) => {
                let v: f64 = text.parse().map_err(|_| format!("could not convert string to float: {}", quoted(text)))?;
                if !(low..=high).contains(&v) {
                    return Err(format!("expected {low} to {high}"));
                }
                *match name {
                    "period" => &mut self.period,
                    "fps" => &mut self.fps,
                    "eye_fps" => &mut self.eye_fps,
                    _ => &mut self.info_refresh,
                } = v;
            }
            Kind::FontSize => {
                self.font_size = if text.eq_ignore_ascii_case("auto") {
                    None
                } else {
                    let v = text.parse().ok().filter(|v| (6..=72).contains(v));
                    Some(v.ok_or("expected auto or 6 to 72")?)
                }
            }
            Kind::Colour => self.bg = try_hex(text).ok_or("expected #rrggbb")?,
            Kind::OptionalColour => {
                self.accent = if text.is_empty() { None } else { Some(try_hex(text).ok_or("expected #rrggbb")?) }
            }
            Kind::Views => {
                let found: Option<Vec<_>> =
                    names(text).iter().map(|n| VIEWS.iter().find(|v| *v == n).copied()).collect();
                self.views = found
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| format!("expected a list of {}", VIEWS.join(", ")))?;
            }
            Kind::Choice(options) => {
                let v = one_of(text, options)?;
                *match name {
                    "weirdness" => &mut self.weirdness,
                    "tone" => &mut self.tone,
                    "eyes" => &mut self.eyes,
                    "facts" => &mut self.facts,
                    "real_colour" => &mut self.real_colour,
                    "real_light" => &mut self.real_light,
                    _ => &mut self.watch,
                } = v;
            }
            Kind::Flags(options) => {
                let low = text.to_lowercase();
                let given = names(&low);
                if given == ["none"] {
                    self.packs.clear();
                } else if given.is_empty() || given.iter().any(|n| !options.contains(n)) {
                    return Err(format!("expected none or a list of {}", options.join(", ")));
                } else {
                    self.packs = options.iter().filter(|o| given.contains(o)).copied().collect();
                }
            }
            Kind::Text | Kind::OptionalText => {
                // a value that goes on over lines, as Python joins them
                let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                let text = lines.join(if name == "never_mention" { "," } else { " " });
                if text.is_empty() && kind == Kind::Text {
                    return Err("must not be empty".into());
                }
                *match name {
                    "monitor" => &mut self.monitor,
                    "font" => &mut self.font,
                    "fastfetch" => &mut self.fastfetch,
                    "logo" => &mut self.logo,
                    "structure" => &mut self.structure,
                    _ => &mut self.never_mention,
                } = text;
            }
        }
        Ok(())
    }

    /// The weirdness as a number, 0 (off) to 4 (unhinged).
    pub fn level(&self) -> i32 {
        LEVELS.iter().position(|l| *l == self.weirdness).unwrap_or(0) as i32
    }
}

/// `text` in quotes, as Python's repr writes it.
pub fn quoted(text: &str) -> String {
    let inner = text.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t");
    if inner.contains('\'') && !inner.contains('"') {
        format!("\"{inner}\"")
    } else {
        format!("'{}'", inner.replace('\'', "\\'"))
    }
}

fn base_dir(variable: &str, below_home: &str) -> PathBuf {
    match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(v) => v.into(),
        None => Path::new(&std::env::var_os("HOME").unwrap_or_default()).join(below_home),
    }
}

pub fn default_path() -> PathBuf {
    base_dir("XDG_CONFIG_HOME", ".config").join("stareback/config.ini")
}

pub fn data_dir() -> PathBuf {
    base_dir("XDG_DATA_HOME", ".local/share").join("stareback")
}

/// What an INI file holds, read by the rules of Python's configparser: `=` or `:` after a key,
/// `#` and `;` start a comment line, an indented line goes on with the value above it, a key
/// given twice keeps its last value, and [DEFAULT] counts for every section.
#[derive(Default)]
struct Ini {
    above: Vec<String>,                  // keys above any section
    ours: Option<Vec<(String, String)>>, // the entries of our section
    defaults: Vec<(String, String)>,
    bad: Vec<(usize, String)>, // lines that are nothing: (number, text)
}

fn read_ini(text: &str) -> Ini {
    #[derive(Clone, Copy, PartialEq)]
    enum In {
        Above,
        Ours,
        Default,
        Other,
    }
    let mut ini = Ini::default();
    let mut other = Vec::new();
    let mut top = Vec::new();
    let (mut section, mut indent, mut open) = (In::Above, 0, false);
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let entries: &mut Vec<(String, String)> = match section {
            In::Above => &mut top,
            In::Ours => ini.ours.get_or_insert_with(Vec::new),
            In::Default => &mut ini.defaults,
            In::Other => &mut other,
        };
        if line.starts_with(['#', ';']) {
            continue;
        }
        if line.is_empty() {
            if let Some((_, value)) = entries.last_mut().filter(|_| open) {
                value.push('\n');
            }
            continue;
        }
        let at = raw.chars().take_while(|c| c.is_whitespace()).count();
        if let Some((_, value)) = entries.last_mut().filter(|_| open && at > indent) {
            value.push('\n');
            value.push_str(line);
            continue;
        }
        indent = at;
        if let Some(end) = line.rfind(']').filter(|&end| line.starts_with('[') && end > 1) {
            section = match &line[1..end] {
                SECTION => In::Ours,
                "DEFAULT" => In::Default,
                _ => In::Other,
            };
            if section == In::Ours {
                ini.ours.get_or_insert_with(Vec::new);
            }
            open = false;
            continue;
        }
        match line.split_once(['=', ':']) {
            Some((key, value)) if !key.trim().is_empty() => {
                let key = key.trim_end().to_lowercase();
                entries.retain(|(k, _)| *k != key);
                entries.push((key, value.trim().to_string()));
                open = true;
            }
            _ => ini.bad.push((i + 1, line.to_string())),
        }
    }
    ini.above = top.into_iter().map(|(k, _)| k).collect();
    ini
}

/// Settings from the file over the defaults, and a warning for each line that was not used. A
/// missing file is no warning; an unreadable one gives the defaults and one warning.
pub fn load(path: &Path) -> (Config, Vec<String>) {
    let mut cfg = Config::default();
    let p = path.display();
    let text = match std::fs::read(path).map(String::from_utf8) {
        Ok(Ok(text)) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (cfg, vec![]),
        Ok(Err(_)) => return (cfg, vec![format!("{p}: unreadable, using defaults (not UTF-8)")]),
        Err(e) => return (cfg, vec![format!("{p}: unreadable, using defaults ({e})")]),
    };
    let ini = read_ini(&text);
    let Some(ours) = ini.ours else {
        // an empty file is no mistake; otherwise one warning says it all
        let empty = text.trim().is_empty();
        return (cfg, if empty { vec![] } else { vec![format!("{p}: no [{SECTION}] section, using defaults")] });
    };
    let mut warnings: Vec<String> =
        ini.bad.iter().map(|(n, line)| format!("{p}: line {n} ignored: {}", quoted(line))).collect();
    warnings.extend(ini.above.iter().map(|k| format!("{p}: {} is above [{SECTION}], ignored", quoted(k))));
    let inherited = ini.defaults.iter().filter(|(k, _)| !ours.iter().any(|(o, _)| o == k));
    for (key, value) in inherited.chain(&ours) {
        let name = key.replace('-', "_");
        if GONE.contains(&name.as_str()) {
            continue; // from an older version: no mistake
        }
        if !FIELDS.iter().any(|f| f.0 == name) {
            warnings.push(format!("{p}: unknown setting {} ignored", quoted(key)));
        } else if let Err(e) = cfg.set(&name, value) {
            warnings.push(format!("{p}: {key} = {} ignored: {e}", quoted(value.trim())));
        }
    }
    (cfg, warnings)
}

pub fn warn(warnings: &[String]) {
    for w in warnings {
        crate::say!("{w}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> (Config, Vec<String>) {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!("stareback-config-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, text).unwrap();
        let (cfg, warnings) = load(&path);
        std::fs::remove_file(&path).unwrap();
        let p = format!("{}: ", path.display());
        (cfg, warnings.iter().map(|w| w.replace(&p, "")).collect())
    }

    #[test]
    fn bad_lines_are_ignored_one_warning_each_and_the_rest_is_used() {
        let (c, w) = read("[stareback]\nperiod = -3\nbg = red\nviews = card,nope\ncolour = blue\nfps = 15\neye = maybe\n");
        assert_eq!((c.fps, c.period, c.bg, c.eye), (15.0, 60.0, hex("#0b0e14"), true));
        assert_eq!(w.len(), 5);
        assert!(w.contains(&"unknown setting 'colour' ignored".into()), "{w:?}");
        assert!(w.contains(&"period = '-3' ignored: expected 5 to 3600".into()), "{w:?}");
    }

    #[test]
    fn a_stray_line_or_a_repeated_key_keeps_every_valid_setting() {
        let (c, w) = read("[stareback]\nmonitor = DP-4\nfps = 15\njust some words\nperiod = 30\nfps = 12\n");
        assert_eq!((c.monitor.as_str(), c.period, c.fps), ("DP-4", 30.0, 12.0));
        assert_eq!(w, ["line 4 ignored: 'just some words'"]);
        for above in ["oops\n", "fps = 3\n", "# a note\noops\n"] {
            let (c, w) = read(&format!("{above}[stareback]\nmonitor = DP-4\nfps = 12\n"));
            assert_eq!((c.monitor.as_str(), c.fps, w.len()), ("DP-4", 12.0, 1), "{w:?}");
        }
    }

    /// As the README promises: nothing flickers and nothing is counted until it is switched on. Also in test_config.py.
    #[test]
    fn what_flickers_or_counts_is_off_until_switched_on() {
        let c = Config::default();
        assert_eq!((c.weirdness, c.watch, c.eyes), ("off", "off", "one"));
        assert!(!c.views.contains(&"you"), "{:?}", c.views);
        assert_eq!(read("[stareback]\n"), (c, vec![]), "an empty file switches nothing on");
    }

    /// The settings window reads the same file: test_config.py has the same test.
    #[test]
    fn only_a_line_feed_breaks_a_line() {
        for odd in ['\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'] {
            let text = format!("a{odd}b");
            let (c, w) = read(&format!("[stareback]\r\nnever_mention = {text}\r\n  c\r\nfps = 30\r\n"));
            assert_eq!((c.never_mention, c.fps, w), (format!("{text},c"), 30.0, vec![]), "{odd:?}");
        }
    }

    #[test]
    fn files_that_are_no_settings_give_the_defaults() {
        assert_eq!(read("\n"), (Config::default(), vec![]));
        for text in ["not ini at all\n", "[other]\nfps = 3\n"] {
            let (c, w) = read(text);
            assert_eq!((c, w.len()), (Config::default(), 1));
        }
        assert_eq!(load(Path::new("/none.ini")), (Config::default(), vec![]));
    }

    #[test]
    fn values_are_parsed_as_in_python() {
        let (c, w) = read("[stareback]\nViews: hardware , stats\nfont-size = AUTO\nbg = #ABCDEF\npacks = memes,FILMS\naccent =\nweirdness = Odd\nstructure = title\n  :os\n");
        assert_eq!(w, [""; 0]);
        assert_eq!((c.views.clone(), c.bg, c.packs.clone(), c.level()), (vec!["hardware", "stats"], hex("#abcdef"), vec!["films", "memes"], 2));
        assert_eq!(c.structure, "title :os");
        let mut c = Config::default();
        c.set("packs", "none").unwrap();
        assert!(c.packs.is_empty());
        for (name, text) in [("font_size", "5"), ("font_size", "big"), ("period", "4"), ("fps", "nan"), ("bg", ""), ("views", ""), ("monitor", ""), ("fps", "1000"), ("info_refresh", "0.2"), ("accent", "#12345")] {
            assert!(c.set(name, text).is_err(), "{name} {text}");
        }
    }

    #[test]
    fn a_text_over_several_lines_is_one() {
        let (c, w) = read("[stareback]\nnever_mention = a\n  b\nfont = Mono\n  Bold\n");
        assert_eq!((c.never_mention.as_str(), c.font.as_str(), w.len()), ("a,b", "Mono Bold", 0));
    }
}
