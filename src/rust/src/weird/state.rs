//! What the weird part remembers between runs: one readable JSON file on this PC,
//! `$XDG_DATA_HOME/stareback/state.json`, shared with the Python program. It is never sent
//! anywhere.
//!
//! Always kept: when each scene was last shown, the eye's birthday, achievements, how far the
//! month's story is. Only with Watch on: today's totals (keys, clicks, mouse distance, seconds per
//! program). Window titles are never written.
//!
//! Deleting the file (the settings window's "Forget everything") makes a running background
//! forget too: `save` finds its file gone, starts afresh and says so once.
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::schedule::Date;

/// Today's totals.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub keys: i64,
    pub clicks: i64,
    pub metres: f64,
    pub breaks: i64,
    pub switches: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    path: PathBuf,
    saved_once: bool,
    pub born: String,
    pub date: String,
    pub shown: BTreeMap<String, f64>, // scene -> when, in seconds since 1970
    pub achievements: Vec<String>,
    pub runs: i64,
    pub last_seen: f64,
    pub recruits: i64,
    pub story_day: String,
    pub story: i64,
    pub ring: String,
    pub button: i64,
    pub today: Day,
    pub apps: BTreeMap<String, f64>, // program -> seconds today
}

pub fn default_path() -> PathBuf {
    crate::config::data_dir().join("state.json")
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|v| v.is_finite() && (0.0..1e15).contains(v))
}

fn numbers(v: &Value) -> BTreeMap<String, f64> {
    let all = v.as_object().into_iter().flatten();
    all.filter_map(|(k, v)| Some((k.clone(), number(v)?))).collect()
}

fn count(v: &Value) -> i64 {
    v.as_i64().filter(|v| (0..1_000_000_000_000_000).contains(v)).unwrap_or(0)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

impl State {
    fn fresh(path: PathBuf, today: Date) -> State {
        State {
            path,
            saved_once: false,
            born: today.to_string(),
            date: today.to_string(),
            shown: BTreeMap::new(),
            achievements: vec![],
            runs: 0,
            last_seen: 0.0,
            recruits: 0,
            story_day: String::new(),
            story: 0,
            ring: String::new(),
            button: 0,
            today: Day::default(),
            apps: BTreeMap::new(),
        }
    }

    /// What the file holds; a hand-edited or damaged value falls back to its default, one by one.
    pub fn load(path: PathBuf, today: Date) -> State {
        let mut s = State::fresh(path, today);
        let read = std::fs::read(&s.path).ok();
        let v: Value = read.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        if v.is_object() {
            s.born = text(&v["born"]).unwrap_or(s.born);
            s.date = text(&v["date"]).unwrap_or(s.date);
            s.shown = numbers(&v["shown"]);
            s.achievements = v["achievements"].as_array().into_iter().flatten().filter_map(text).collect();
            s.runs = count(&v["runs"]);
            s.last_seen = number(&v["last_seen"]).unwrap_or(0.0);
            s.recruits = count(&v["recruits"]);
            s.story_day = text(&v["story_day"]).unwrap_or_default();
            s.story = count(&v["story"]);
            s.ring = text(&v["ring"]).unwrap_or_default();
            s.button = count(&v["button"]);
            let t = &v["today"];
            s.today = Day {
                keys: count(&t["keys"]),
                clicks: count(&t["clicks"]),
                metres: number(&t["metres"]).unwrap_or(0.0),
                breaks: count(&t["breaks"]),
                switches: count(&t["switches"]),
            };
            s.apps = numbers(&v["apps"]);
            s.saved_once = true;
        }
        s.day(today);
        s
    }

    fn json(&self) -> Value {
        let map = |m: &BTreeMap<String, f64>| -> Map<String, Value> { m.iter().map(|(k, v)| (k.clone(), json!(v))).collect() };
        let t = &self.today;
        json!({
            "born": self.born, "date": self.date, "shown": map(&self.shown), "achievements": self.achievements,
            "runs": self.runs, "last_seen": self.last_seen, "recruits": self.recruits,
            "story_day": self.story_day, "story": self.story, "ring": self.ring, "button": self.button,
            "today": {"keys": t.keys, "clicks": t.clicks, "metres": t.metres, "breaks": t.breaks, "switches": t.switches},
            "apps": map(&self.apps),
        })
    }

    /// Start a new day's totals when the date changed; true if it did.
    pub fn day(&mut self, today: Date) -> bool {
        let today = today.to_string();
        if self.date == today {
            return false;
        }
        self.date = today;
        self.today = Day::default();
        self.apps.clear();
        true
    }

    pub fn age_days(&self, today: Date) -> i64 {
        Date::parse(&self.born).map_or(0, |born| (today.days() - born.days()).max(0))
    }

    pub fn last_shown(&self, scene: &str) -> f64 {
        self.shown.get(scene).copied().unwrap_or(0.0)
    }

    /// True the first time `name` is reached.
    pub fn achieve(&mut self, name: &str) -> bool {
        let new = !self.achievements.iter().any(|a| a == name);
        if new {
            self.achievements.push(name.to_string());
        }
        new
    }

    /// Write the file; returns true if it had been deleted since, in which case everything is
    /// forgotten first.
    pub fn save(&mut self, today: Date) -> bool {
        let (forgotten, write) = self.prepare(today);
        self.saved(write());
        forgotten
    }

    /// As `save`, but what it returns has still to be called to write the file, on any thread, and
    /// `saved` to be told how that went.
    pub fn prepare(&mut self, today: Date) -> (bool, impl FnOnce() -> bool + Send + 'static) {
        let forgotten = self.saved_once && !self.path.exists();
        if forgotten {
            *self = State::fresh(std::mem::take(&mut self.path), today);
        }
        let (path, text) = (self.path.clone(), self.text());
        // a full or read-only disk must not stop the wallpaper
        (forgotten, move || text.and_then(|t| write(&path, &t)).is_ok())
    }

    pub fn saved(&mut self, well: bool) {
        self.saved_once |= well;
    }

    fn text(&self) -> std::io::Result<Vec<u8>> {
        let mut out = Vec::new();
        let format = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut ser = serde_json::Serializer::with_formatter(&mut out, format);
        serde::Serialize::serialize(&self.json(), &mut ser)?;
        Ok(out)
    }
}

fn write(path: &Path, text: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    // only its owner may read it
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    file.write_all(text)?;
    drop(file);
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn it_round_trips_survives_damage_and_forgets() {
        let day = Date::parse("2026-12-16").unwrap();
        let path = std::env::temp_dir().join(format!("stareback-state-{}/state.json", std::process::id()));
        let mut s = State::load(path.clone(), day);
        s.shown.insert("angel".into(), 5.5);
        s.today.keys = 12;
        s.apps.insert("firefox".into(), 61.0);
        assert!(s.achieve("night") && !s.achieve("night"));
        assert!(!s.save(day));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(State::load(path.clone(), day), s);
        let next = State::load(path.clone(), Date::from_days(day.days() + 2));
        assert_eq!((next.today.keys, next.apps.len(), next.last_shown("angel")), (0, 0, 5.5));
        assert_eq!(next.age_days(Date::from_days(day.days() + 2)), 2);

        std::fs::write(&path, r#"{"born": 7, "runs": "x", "story": 3, "shown": {"a": 1, "b": "c", "d": -1}}"#).unwrap();
        let d = State::load(path.clone(), day);
        assert_eq!((d.born.as_str(), d.runs, d.story, d.shown.len()), ("2026-12-16", 0, 3, 1));

        std::fs::remove_file(&path).unwrap();
        assert!(s.save(day) && s.shown.is_empty() && path.exists() && !s.save(day));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
