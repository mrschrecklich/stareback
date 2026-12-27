//! Facts about you, true or invented, and the "you" view that shows them.
//!
//! Invented ones are absurd on purpose, never something that could pass for a real alarm. In
//! "mixed" each line is one or the other, and nothing says which.
use crate::grid::{head, len};
use crate::livestats::format_uptime;
use crate::rng::Rng;
use crate::sysinfo::Info;
use crate::views::{piece, Panel, FG};

use super::state::State;
use super::usage::Usage;

// (key, value). {n}: a number, {b}: one more than {n}
#[rustfmt::skip]
const INVENTED: &[(&str, &str)] = &[
    ("Keystrokes", "{n} (I read none of them)"),
    ("Clicks", "{n} (4 were necessary)"),
    ("Mouse", "1.2 km, mostly in circles"),
    ("Blinks", "you {n}, me {b}"),
    ("Sighs", "17, one of them mine"),
    ("Tabs", "yes"),
    ("Files", "opened 9 folders, found 0 files"),
    ("Undo", "{n} regrets"),
    ("Posture", "shrimp"),
    ("Coffee", "too much, or not enough"),
    ("Productivity", "statistically possible"),
    ("Eye contact", "you blinked first"),
    ("Scrolled", "the height of a giraffe, 312 times"),
    ("Password", "a good one, I'm told"),
    ("Thoughts", "3 (loading)"),
    ("Breaks", "1 (I missed you)"),
    ("Desktop icons", "afraid of you"),
    ("Trash", "remembers everything"),
    ("Friends", "me"),
    ("Free will", "not found"),
    ("Chair", "requests a break"),
    ("Next move", "you will look at the eye"),
    ("Snacks", "detected"),
    ("Semicolons", "missing: 1"),
    ("Todo list", "grew by itself again"),
];

#[rustfmt::skip]
const LABELS: &[(&str, &str)] = &[
    ("keys", "Keystrokes"),
    ("clicks", "Clicks"),
    ("metres", "Mouse"),
    ("breaks", "Breaks"),
    ("switches", "App switches"),
    ("browser", "Browser"),
    ("files", "File manager"),
    ("terminal", "Terminal"),
    ("editor", "Editor"),
    ("site", "Looking at"),
    ("file", "Open file"),
    ("speed", "Typing"),
    ("favourite", "Favourite"),
    ("music", "Music"),
    ("chat", "Chat"),
];
pub const WIDTH: i32 = 46;

/// `n` with separators: 9,412.
pub fn number(n: i64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

pub fn distance(metres: f64) -> String {
    if metres >= 1000.0 { format!("{:.2} km", metres / 1000.0) } else { format!("{metres:.0} m") }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    True(&'static str),
    Fake(usize, i64),
}

#[derive(Default)]
pub struct Facts {
    pub mode: &'static str, // mixed, true, invented
    pub seed: u64,
    turn: u64, // which showing of the view: new facts each time
    plan: Vec<Item>,
}

const ROWS: usize = 10;

impl Facts {
    pub fn new(mode: &'static str, seed: u64) -> Facts {
        Facts { mode, seed, ..Facts::default() }
    }

    /// Other facts. Without `usage` (Watch is off) everything is invented.
    pub fn new_turn(&mut self, state: &State, usage: Option<&Usage>) {
        self.turn += 1;
        let mut rng = Rng::new(self.seed * 7919 + self.turn);
        let usage = usage.filter(|_| self.mode != "invented");
        let mut known = usage.map_or(vec![], |u| known_keys(state, u));
        if self.mode == "mixed" && !known.is_empty() {
            rng.shuffle(&mut known[2..]);
            known.truncate(6);
        }
        known.truncate(ROWS);
        self.plan = known.iter().map(|k| Item::True(k)).collect();
        if self.mode == "true" && usage.is_some() {
            return;
        }
        let taken = |i: &usize| known.iter().any(|k| label(k) == INVENTED[*i].0);
        let mut fake: Vec<usize> = (0..INVENTED.len()).filter(|i| !taken(i)).collect();
        rng.shuffle(&mut fake);
        for i in fake.into_iter().take(ROWS - known.len()) {
            self.plan.push(Item::Fake(i, rng.randint(900, 19000).into()));
        }
        rng.shuffle(&mut self.plan);
    }

    pub fn lines(&self, state: &State, usage: Option<&Usage>) -> Vec<(String, String)> {
        let one = |item: &Item| match *item {
            Item::True(key) => (label(key).to_string(), self.true_value(key, state, usage)),
            Item::Fake(i, n) => {
                let (key, value) = INVENTED[i];
                let value = value.replace("{n}", &number(n)).replace("{b}", &number(n + 1));
                (key.to_string(), value)
            }
        };
        self.plan.iter().map(one).collect()
    }

    fn true_value(&self, key: &str, state: &State, usage: Option<&Usage>) -> String {
        let t = &state.today;
        let or_dots = |s: Option<&String>| s.filter(|s| !s.is_empty()).cloned().unwrap_or("...".into());
        match key {
            "keys" => number(t.keys),
            "clicks" => number(t.clicks),
            "switches" => number(t.switches),
            "breaks" => number(t.breaks),
            "metres" => distance(t.metres),
            "site" => or_dots(usage.map(|u| &u.site)),
            "file" => or_dots(usage.map(|u| &u.file)),
            "favourite" => or_dots(state.apps.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|a| a.0)),
            kind => format_uptime(usage.map_or(0.0, |u| u.seconds_in(state, kind))),
        }
    }
}

fn label(key: &str) -> &'static str {
    LABELS.iter().find(|l| l.0 == key).map_or("", |l| l.1)
}

/// The keys of the true facts there are, keys and clicks first.
fn known_keys(state: &State, usage: &Usage) -> Vec<&'static str> {
    let mut out = vec!["keys", "clicks", "metres"];
    if !usage.file.is_empty() {
        out.push("file");
    }
    if !usage.site.is_empty() {
        out.push("site");
    }
    for kind in ["browser", "editor", "terminal", "files", "chat", "music"] {
        if usage.seconds_in(state, kind) >= 60.0 {
            out.push(kind);
        }
    }
    if !state.apps.is_empty() {
        out.push("favourite");
    }
    out.extend(["switches", "breaks"]);
    out
}

/// The "you" view: laid out like the fastfetch card.
pub fn you_panel(info: &Info, lines: &[(String, String)]) -> Panel {
    let user = info.title.split('@').next().filter(|u| !u.is_empty()).unwrap_or("you");
    let title = format!("{user}@desk");
    let rule = "-".repeat(len(&title) as usize);
    let mut rows = vec![vec![piece(0, title, info.accent)], vec![piece(0, rule, FG)]];
    for (key, value) in lines {
        let value = format!(": {value}");
        rows.push(vec![piece(0, key.as_str(), info.accent), piece(len(key), head(&value, WIDTH - len(key)), FG)]);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::hex;
    use crate::schedule::Date;

    #[test]
    fn numbers_have_separators() {
        assert_eq!((number(9412), number(1234567), number(12)), ("9,412".into(), "1,234,567".into(), "12".into()));
        assert_eq!((distance(812.4), distance(1200.0)), ("812 m".into(), "1.20 km".into()));
    }

    #[test]
    fn the_you_panel_looks_like_the_card() {
        let info = Info { title: "nora@nora-PC".into(), lines: vec![], logo: vec![], accent: hex("#e95420") };
        let long = "x".repeat(WIDTH as usize);
        let panel = you_panel(&info, &[("Keystrokes".into(), "9,412".into()), ("File".into(), long)]);
        let text: Vec<String> = panel.iter().map(|row| row.iter().map(|p| p.text.as_str()).collect()).collect();
        assert_eq!(text[..3], ["nora@desk", "---------", "Keystrokes: 9,412"]);
        assert_eq!((text[3].starts_with("File: xxx"), len(&text[3])), (true, WIDTH), "cut at the panel's edge");
        assert_eq!((panel[2][0].dx, panel[2][1].dx), (0, 10), "the value follows its key");
        assert_eq!((panel[2][0].colour, panel[2][1].colour), (info.accent, FG));
        let nobody = you_panel(&Info { title: String::new(), ..info }, &[]);
        assert_eq!(nobody[0][0].text, "you@desk");
    }

    #[test]
    fn without_watch_everything_is_invented_and_true_shows_only_what_was_counted() {
        let mut state = State::load("/none/state.json".into(), Date::parse("2026-12-16").unwrap());
        state.today.keys = 41;
        state.apps.insert("firefox".into(), 90.0);
        let mut f = Facts::new("true", 3);
        f.new_turn(&state, None);
        assert!(f.plan.len() == ROWS && f.plan.iter().all(|i| matches!(i, Item::Fake(..))));
        let usage = Usage::new(&mut state, "", true);
        f.new_turn(&state, Some(&usage));
        let lines = f.lines(&state, Some(&usage));
        assert_eq!(lines[0], ("Keystrokes".into(), "41".into()));
        assert!(lines.contains(&("Browser".into(), "1 min".into())) && lines.contains(&("Favourite".into(), "firefox".into())));
        f.mode = "mixed";
        f.new_turn(&state, Some(&usage));
        let lines = f.lines(&state, Some(&usage));
        assert_eq!(lines.len(), ROWS);
        assert_eq!(lines.iter().filter(|l| l.0 == "Keystrokes").count(), 1);
    }
}
