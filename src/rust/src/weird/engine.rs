//! The director: decides when something weird happens, runs one scene at a time, and keeps the
//! moods, the swarm and the "you" view going. The renderer calls it; it never touches the window.
//!
//! Once a second `second()` looks at the system and may start a scene. While one runs, `target`,
//! `frame`, `eye` and `look` pass the wallpaper's cells through it. A scene that panics is ended,
//! reported once and left out; it never takes the wallpaper down.
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::config::Config;
use crate::eye::{Eye, Hurt, GREYS, LID_BASE};
use crate::grid::{Colour, Grid, Loose, hex, len};
use crate::livestats::Snapshot;
use crate::real::turn::{Real, Turn};
use crate::rng::Rng;
use crate::schedule::{process_time, unix_now, Wall};
use crate::sysinfo::Info;
use crate::views::Panel;

use super::draw;
use super::facts::Facts;
use super::scene::{Area, Ctx, Kind, Meta, Scene, EYE, FRAME, LOOK, TARGET};
use super::scenes_long::ACHIEVEMENTS;
use super::senses::{newest_crash, Event, Senses};
use super::state::{self, State};
use super::swarm::{Look, Swarm};
use super::usage::{Report, Usage};
use super::watch::Watch;
use super::MODULES;

// per level: mean seconds between scenes, and the quiet kept after a scene before an event's
const GAPS: [f64; 5] = [f64::INFINITY, 900.0, 360.0, 150.0, 45.0];
const EVENT_GAP: [f64; 5] = [f64::INFINITY, 120.0, 60.0, 30.0, 10.0];
// mean seconds between two real eyes
const REAL_GAPS: [f64; 5] = [f64::INFINITY, 7200.0, 1800.0, 720.0, 300.0];
const SAVE_EVERY: f64 = 60.0;
// what is still true when somebody looks at last; of the others the moment is over by then
const LASTING: [Event; 6] = ["achievement", "birthday", "neglected", "forgotten", "over9000", "keys10000"];
const MARKS: [(i64, Event); 2] = [(9001, "over9000"), (10000, "keys10000")];

pub fn load_scenes() -> Vec<Box<dyn Scene>> {
    MODULES.iter().flat_map(|(_, scenes)| scenes()).collect()
}

/// False: the wallpaper as it was before any of this, with no engine at all.
pub fn needed(cfg: &Config, scene: Option<&str>) -> bool {
    scene.is_some() || cfg.weirdness != "off" || cfg.eyes != "one" || cfg.watch != "off" || cfg.views.contains(&"you")
}

/// Your own messages: one a line in lines.txt beside the settings file; # starts a comment.
fn own_lines() -> Vec<String> {
    let text = std::fs::read_to_string(crate::config::default_path().with_file_name("lines.txt"));
    let text = text.unwrap_or_default();
    let rows = text.lines().map(str::trim).filter(|r| !r.is_empty() && !r.starts_with('#'));
    rows.take(500).map(|r| draw::head(r, 200).to_string()).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    Calm,
    Sleepy,
    Hot(i32), // stage 1 to 3
}

pub struct Engine {
    pub cfg: Config,
    level: i32,
    pub ctx: Ctx,
    pub scenes: Vec<Box<dyn Scene>>,
    forced: Option<String>,
    pub senses: Senses,
    pub watch: Option<Watch>,
    active: Option<usize>,
    began: f64,
    loose: [Vec<Loose>; 2], // what the scene has between the cells: from `frame`, from `eye`
    loose_new: bool,
    spans: Vec<(i32, i32)>, // per row, the columns a covering eye spans (first > last: none)
    pub gen: u64,           // bumped when a scene starts or ends
    t0: Option<f64>,
    quiet_since: f64,
    next_at: f64,
    turn: Option<Turn>, // the real eye; None: there is no file with its pictures
    turned: bool,       // it was looked for
    opening: Option<std::thread::JoinHandle<Option<Turn>>>, // on a thread: it reads the disk
    real_long: Option<f64>, // a real eye is here, for so long
    next_real: f64,
    hurt: Hurt,
    pub pending: Vec<Event>,
    save_at: f64,
    writer: Option<std::thread::JoinHandle<bool>>, // the disk may be slow: no frame waits for it
    cpu_seen: Option<(f64, f64)>,
    hot: f64, // how long the CPU has been busy, for the moods
    dizzy_until: f64,
    pub mood: Mood,
    pub failed: BTreeSet<&'static str>,
    last_kind: &'static str,
    last_tick: f64,
    content: Option<Area>,
    shape: (String, i32, i32, Vec<String>), // the panel on screen: view, place and keys
    closed: bool,
}

impl Engine {
    /// The wallpaper's engine: the real state file, senses and Watch.
    pub fn new(cfg: Config, scene: Option<String>) -> Engine {
        let state = State::load(state::default_path(), Wall::at(unix_now()).date);
        let watch = (cfg.watch != "off").then(|| Watch::new(cfg.watch, &cfg.never_mention));
        let mut e = Engine::with(cfg, state, Senses::new(newest_crash), Rng::fresh());
        e.forced = scene;
        let may = e.forced.as_ref().map_or(e.level > 0 && e.cfg.real_eyes, |s| s.starts_with("real-"));
        if may && e.cfg.eye {
            e.opening = std::thread::Builder::new().name("open".into()).spawn(Turn::open).ok();
        }
        e.watch = watch;
        e.ctx.own_lines = own_lines();
        e
    }

    /// One with these parts and no helper, for tests and pictures.
    pub fn with(cfg: Config, mut state: State, senses: Senses, mut rng: Rng) -> Engine {
        let level = cfg.level();
        let usage = (cfg.watch != "off").then(|| Usage::new(&mut state, &cfg.never_mention, cfg.watch == "full"));
        state.runs += 1;
        let ctx = Ctx {
            cols: 200,
            rows: 50,
            cw: 12,
            ch: 23,
            accent: draw::CYAN,
            bg: cfg.bg,
            user: "you".into(),
            host: "this PC".into(),
            level: level.max(1),
            tone: cfg.tone,
            look: (cfg.real_colour, cfg.real_light),
            wall: Wall::at(unix_now()),
            now: 0.0,
            uptime: 0.0,
            cpu: 0.0,
            mem: 0.0,
            own_cpu: 0.0,
            eye_box: None,
            panel: (0, 0, 0, 0),
            panel_rows: vec![],
            pointer: (0.0, 0.0),
            idle: 0.0,
            away: 0.0,
            app: String::new(),
            app_name: String::new(),
            facts: Facts::new(cfg.facts, rng.randrange(1 << 20) as u64),
            usage,
            achievement: None,
            scenes_shown: 0,
            runtime: 0.0,
            view: String::new(),
            state,
            own_lines: vec![],
            loose: vec![],
            rng,
            swarm: None,
            solid: vec![],
        };
        Engine {
            cfg,
            level,
            ctx,
            scenes: load_scenes(),
            forced: None,
            senses,
            watch: None,
            active: None,
            began: 0.0,
            loose: Default::default(),
            loose_new: false,
            spans: vec![],
            gen: 0,
            t0: None,
            quiet_since: 0.0,
            next_at: f64::INFINITY,
            turn: None,
            turned: false,
            opening: None,
            real_long: None,
            next_real: f64::INFINITY,
            hurt: Hurt::default(),
            pending: vec![],
            save_at: 0.0,
            writer: None,
            cpu_seen: None,
            hot: 0.0,
            dizzy_until: -1.0,
            mood: Mood::Calm,
            failed: BTreeSet::new(),
            last_kind: "",
            last_tick: 0.0,
            content: None,
            shape: Default::default(),
            closed: false,
        }
    }

    /// The running scene.
    pub fn active(&self) -> Option<&Meta> {
        self.active.map(|i| self.scenes[i].meta())
    }

    fn uses(&self, hook: u8) -> Option<usize> {
        self.active.filter(|&i| self.scenes[i].meta().hooks & hook != 0)
    }

    // -- places, told by the renderer -------------------------------------------------------------

    /// The text grid and a cell's size, the eye's box or None, and all the layout reserves,
    /// which the swarm keeps clear of.
    pub fn place(&mut self, info: &Info, size: (i32, i32), cell: (i32, i32), eye_box: Option<Area>, content: Area) {
        let c = &mut self.ctx;
        let (user, host) = info.title.split_once('@').unwrap_or((&info.title, "this PC"));
        let mut first = user.chars();
        c.user = first.next().map_or("you".into(), |f| f.to_uppercase().chain(first).collect());
        c.host = host.into();
        c.eye_box = eye_box;
        let old = ((c.cols, c.rows), (c.cw, c.ch), std::mem::replace(&mut c.accent, info.accent), self.content);
        let new = (size, cell, info.accent, Some(content)) != old;
        if new || c.swarm.is_none() {
            ((c.cols, c.rows), (c.cw, c.ch)) = (size, cell);
            if self.cfg.eyes != "one" {
                let look = Look { cell: (cell.0 as f64, cell.1 as f64), accent: info.accent, bg: c.bg };
                let mut swarm = Swarm::new(self.cfg.eyes, size, content, look);
                swarm.solid = c.solid.clone();
                swarm.recruit(1 + c.state.recruits);
                if self.cfg.eyes == "random" {
                    let seed = (c.rng.random() * 1e9) as u64;
                    swarm.wander(Rng::new(seed), c.swarm.as_ref().filter(|s| !s.fresh()).map(Swarm::here));
                }
                c.swarm = Some(swarm);
            }
        }
        self.content = Some(content);
    }

    /// The panel on screen, as the lies and the reading eye need it.
    pub fn show_panel(&mut self, panel: &Panel, row0: i32, col0: i32, view: &str) {
        let mut rows = Vec::new();
        for (r, row) in (row0..).zip(panel) {
            let mut text = String::new();
            for p in row {
                text = draw::ljust(&text, p.dx, ' ') + &p.text;
            }
            rows.push((r, col0, text));
        }
        // a scene keeps places in the panel it began on; on another one they could hit the clock
        let keys = rows.iter().map(|(_, _, t)| t.split_once(": ").map_or(String::new(), |k| k.0.into()));
        let shape = (view.to_string(), row0, col0, keys.collect());
        if self.active.is_some() && shape != self.shape {
            self.end(self.ctx.now);
        }
        self.shape = shape;
        let width = rows.iter().map(|(_, _, t)| len(t)).max().unwrap_or(0);
        self.ctx.panel = (row0, col0, rows.len() as i32, width);
        self.ctx.panel_rows = rows;
        self.ctx.view = view.into();
    }

    // -- the "you" view -----------------------------------------------------------------------------

    pub fn new_facts(&mut self) {
        let c = &mut self.ctx;
        c.facts.new_turn(&c.state, c.usage.as_ref());
    }

    pub fn fact_lines(&self) -> Vec<(String, String)> {
        self.ctx.facts.lines(&self.ctx.state, self.ctx.usage.as_ref())
    }

    // -- time -----------------------------------------------------------------------------------------

    /// The cursor, in pixels on this monitor.
    pub fn pointer(&mut self, now: f64, x: f64, y: f64) {
        let c = &mut self.ctx;
        c.pointer = (x, y);
        let (r, col) = c.eye_centre();
        let (cw, ch) = (c.cw as f64, c.ch as f64);
        self.senses.pointer(now, (x, y), (col * cw, r * ch), (c.cols as f64 * cw, c.rows as f64 * ch));
        c.idle = self.senses.idle(now);
    }

    /// Once a second: look around, count, and maybe start a scene.
    pub fn second(&mut self, now: f64, wall: Wall, snap: Option<&Snapshot>) {
        let first = self.t0.is_none();
        if first {
            self.t0 = Some(now);
            self.last_tick = now;
            self.quiet_since = now - 60.0;
            self.next_at = now + self.gap() * 0.4;
            self.next_real = now + self.real_gap() * 0.5;
            self.save_at = now; // at once, so there is something to forget
        }
        let dt = (now - self.last_tick).clamp(0.0, 5.0);
        self.last_tick = now;
        let c = &mut self.ctx;
        (c.now, c.wall, c.runtime) = (now, wall, now - self.t0.unwrap_or(now));
        if let Some(s) = snap {
            (c.cpu, c.uptime, c.mem) = (s.cpu, s.uptime_s, s.mem_share());
        }
        let own = process_time();
        if let Some((used, at)) = self.cpu_seen.filter(|s| now > s.1) {
            c.own_cpu += (100.0 * (own - used) / (now - at) - c.own_cpu) * 0.1;
        }
        self.cpu_seen = Some((own, now));
        if first {
            if c.uptime < 600.0 {
                self.senses.events.push("boot");
            }
            if c.state.last_seen > 0.0 && wall.timestamp - c.state.last_seen > 3.0 * 86400.0 {
                self.senses.events.push("neglected");
            }
        }
        self.new_day(&wall);
        self.count(now, dt);
        self.senses.second(now, &wall, self.ctx.cpu, self.ctx.mem);
        self.ctx.idle = self.senses.idle(now);
        self.ctx.away = self.senses.away;
        let new = self.senses.take();
        if self.ctx.usage.is_some() {
            self.ctx.state.today.breaks += new.iter().filter(|e| **e == "return").count() as i64;
        }
        self.pending.extend(new);
        self.moods(now, dt);
        self.achievements();
        // a real eye takes the time it takes
        if self.active().is_some_and(|s| now - self.began >= self.real_long.unwrap_or(s.length)) {
            self.end(now);
        }
        if self.active.is_none() {
            self.direct(now);
        }
        let old = self.pending.len().saturating_sub(8);
        self.pending.drain(..old);
        if now >= self.save_at {
            self.save_beside(now);
        }
    }

    fn new_day(&mut self, wall: &Wall) {
        let c = &mut self.ctx;
        c.state.day(wall.date);
        let today = wall.date.to_string();
        if c.state.story_day == today {
            return;
        }
        c.state.story += 1;
        if self.level >= 2 {
            c.state.recruits = (c.state.recruits + c.rng.randint(1, 4) as i64).min(400);
            if let Some(swarm) = &mut c.swarm {
                swarm.recruit(1 + c.state.recruits);
            }
        }
        let born = &c.state.born;
        if born.len() == 10 && born.get(5..) == today.get(5..) && born.get(..4) != today.get(..4) {
            self.pending.push("birthday");
        }
        c.state.story_day = today;
    }

    fn count(&mut self, now: f64, dt: f64) {
        let metres = self.senses.take_metres();
        let c = &mut self.ctx;
        let Some(usage) = &mut c.usage else { return };
        let before = c.state.today.keys;
        if let Some(watch) = &mut self.watch {
            for r in watch.read() {
                if usage.report(&r, &mut c.state, now) {
                    self.senses.active(now);
                }
            }
            if watch.ended() {
                // the helper is gone: rather no facts than old ones shown as true
                (self.watch, c.usage) = (None, None);
                c.app.clear();
                c.app_name.clear();
                self.pending.retain(|p| *p != "app");
                c.facts.new_turn(&c.state, None);
                return;
            }
        }
        let t = &mut c.state.today;
        t.metres = ((t.metres + metres) * 100.0).round() / 100.0;
        let keys = t.keys;
        if self.senses.idle(now) < 120.0 {
            usage.spend(&mut c.state, dt);
        }
        self.pending.extend(MARKS.iter().filter(|m| before < m.0 && m.0 <= keys).map(|m| m.1));
        (c.app, c.app_name) = (usage.kind.into(), usage.app.clone());
        if !usage.kind.is_empty() && usage.kind != self.last_kind {
            self.pending.push("app");
        }
        self.last_kind = usage.kind;
    }

    /// While the screen is locked: what is typed there may be a password, so it is thrown away
    /// uncounted.
    pub fn skip(&mut self) {
        let c = &mut self.ctx;
        let (Some(watch), Some(usage)) = (&mut self.watch, &mut c.usage) else { return };
        for r in watch.read() {
            usage.report(&Report { keys: 0, clicks: 0, ..r }, &mut c.state, c.now);
        }
    }

    fn achievements(&mut self) {
        if self.level == 0 || !self.cfg.messages {
            return;
        }
        for (key, words, done) in ACHIEVEMENTS {
            let have = self.ctx.state.achievements.iter().any(|a| a == key);
            if !have && done(&self.ctx, &self.pending) {
                self.ctx.state.achieve(key);
                self.ctx.achievement = Some(*words);
                self.pending.push("achievement");
                return;
            }
        }
    }

    // -- choosing --------------------------------------------------------------------------------------

    fn gap(&mut self) -> f64 {
        GAPS[self.level as usize] * self.ctx.rng.expovariate(1.0).clamp(0.4, 2.2)
    }

    fn real_gap(&mut self) -> f64 {
        REAL_GAPS[self.level as usize] * self.ctx.rng.uniform(0.6, 1.4)
    }

    pub fn allowed(&self, s: &Meta) -> bool {
        let cfg = &self.cfg;
        let switch = match s.kind {
            Kind::Message => cfg.messages,
            Kind::Glitch => cfg.glitches,
            Kind::Mood => cfg.moods,
            Kind::Real => cfg.real_eyes,
        };
        self.level > 0
            && s.level <= self.level
            && !self.failed.contains(s.name)
            && switch
            && (s.pack.is_empty() || cfg.packs.contains(&s.pack))
            && (s.tones.is_empty() || cfg.tone == "mixed" || s.tones.contains(&cfg.tone))
    }

    fn rested(&self, s: &Meta) -> bool {
        let ago = self.ctx.wall.timestamp - self.ctx.state.last_shown(s.name);
        let rest = if self.level == 4 { s.rest.min(7200.0) } else { s.rest };
        ago >= rest || ago < 0.0 // < 0: the clock was set back
    }

    pub fn candidates(&mut self, event: &str) -> Vec<usize> {
        let mut out = Vec::new();
        for i in 0..self.scenes.len() {
            let s = self.scenes[i].meta();
            if s.event == event
                && s.kind != Kind::Real
                && self.allowed(s)
                && self.rested(s)
                && self.safely(i, |s, ctx| s.ready(ctx)) == Some(true)
            {
                out.push(i);
            }
        }
        out
    }

    /// Whether there is anybody to play this for: a real eye wants its place to be seen, anything
    /// else a bit of the wallpaper.
    fn seen(&self, real: bool) -> bool {
        let c = &self.ctx;
        c.shows(c.eye_box.filter(|_| real).unwrap_or((0, 0, c.rows, c.cols)))
    }

    fn direct(&mut self, now: f64) {
        if let Some(name) = &self.forced {
            if now - self.quiet_since >= 3.0 {
                if let Some(i) = self.scenes.iter().position(|s| s.meta().name == name) {
                    if !self.seen(self.scenes[i].real().is_some()) {
                        return;
                    }
                    self.begin(i, now);
                }
            }
            return;
        }
        if self.level == 0 {
            self.pending.clear();
            return;
        }
        // nobody sees it: it waits, and does not jump out the moment the window is gone
        if now >= self.next_real && !self.seen(true) {
            self.next_real = now + self.ctx.rng.uniform(4.0, 40.0);
        }
        if !self.seen(false) {
            self.pending.retain(|e| LASTING.contains(e));
            if now >= self.next_at {
                self.next_at = now + self.ctx.rng.uniform(2.0, 20.0);
            }
            return;
        }
        if !self.pending.is_empty() && now - self.quiet_since >= EVENT_GAP[self.level as usize] {
            let event = self.pending.remove(0);
            if event == "app" && self.ctx.rng.random() > 0.3 {
                return; // not every window deserves a comment
            }
            if self.begin_one_of(event, now) {
                return;
            }
        }
        if now >= self.next_real && !self.opens() {
            self.next_real = now + self.real_gap();
            if self.begin_real(now) {
                return;
            }
        }
        if now >= self.next_at {
            self.begin_one_of("", now);
            self.next_at = now + self.gap();
        }
    }

    fn begin_one_of(&mut self, event: &str, now: f64) -> bool {
        let options = self.candidates(event);
        if options.is_empty() {
            return false;
        }
        let weights: Vec<f64> = options.iter().map(|&i| self.scenes[i].meta().weight).collect();
        let k = self.ctx.rng.weighted(&weights);
        self.begin(options[k], now);
        true
    }

    /// One of the ways to turn real, if there is a file with its pictures and a big eye.
    fn begin_real(&mut self, now: f64) -> bool {
        let may = |e: &Engine, i: &usize| e.scenes[*i].meta().kind == Kind::Real && e.allowed(e.scenes[*i].meta());
        let options: Vec<usize> = (0..self.scenes.len()).filter(|i| may(self, i)).collect();
        if options.is_empty() || self.ctx.eye_box.is_none() || !self.can_turn() {
            return false;
        }
        let weights: Vec<f64> = options.iter().map(|&i| self.scenes[i].meta().weight).collect();
        let k = self.ctx.rng.weighted(&weights);
        self.begin(options[k], now);
        true
    }

    /// The file with the pictures is still being opened.
    fn opens(&self) -> bool {
        self.opening.as_ref().is_some_and(|o| !o.is_finished())
    }

    /// There are pictures of a real eye.
    fn can_turn(&mut self) -> bool {
        if let Some(o) = self.opening.take_if(|o| o.is_finished()) {
            (self.turned, self.turn) = (true, o.join().ok().flatten());
        }
        if !std::mem::replace(&mut self.turned, true) && self.turn.is_none() {
            self.turn = Turn::open();
        }
        self.turn.is_some()
    }

    /// This screen cannot show the light: no eye turns real.
    pub fn no_light(&mut self) {
        (self.turned, self.turn, self.opening) = (true, None, None);
    }

    /// Take these pictures, for tests.
    pub fn give(&mut self, turn: Turn) {
        self.turn = Some(turn);
    }

    /// The real eye's own part of the running scene.
    fn turning(&mut self) -> Option<crate::real::turn::Way> {
        self.active.and_then(|i| self.scenes[i].real())
    }

    /// What windows cover of the wallpaper from now on.
    pub fn cover(&mut self, solid: &[crate::cover::Rect]) {
        self.ctx.solid = solid.to_vec();
        if let Some(s) = &mut self.ctx.swarm {
            s.solid = solid.to_vec();
        }
    }

    /// How long the real eye that is here stays; None: there is none.
    pub fn real_long(&self) -> Option<f64> {
        self.real_long
    }

    /// The real eye's frame, with the cursor (x, y) pixels from the eye's centre, and `gaze`, the
    /// character eye's yaw and pitch. None: no such scene runs.
    pub fn real(&mut self, now: f64, cursor: (f64, f64), gaze: (f64, f64)) -> Option<Real> {
        let way = self.turning()?;
        self.ctx.now = now;
        let t = self.t(now);
        let long = self.real_long;
        let ctx = &mut self.ctx;
        let turn = self.turn.as_mut()?;
        let done = catch_unwind(AssertUnwindSafe(|| {
            if long.is_none() {
                turn.start(ctx, way, gaze)?;
            }
            turn.frame(ctx, t, cursor)
        }));
        match done {
            Ok(Ok(Some(real))) => {
                self.real_long = Some(turn.long());
                return Some(real);
            }
            Ok(Ok(None)) => {
                self.end(now); // no big eye any more
                return None;
            }
            Ok(Err(e)) => crate::say!("the real eye failed and does not come again: {e}"),
            Err(_) => crate::say!("the real eye failed and does not come again"),
        }
        self.turn = None;
        self.end(now);
        None
    }

    /// The light of the last real frame, and how much larger than the clips' it is meant.
    pub fn tile(&self) -> Option<(&[u32], f64, [usize; 4])> {
        self.turn.as_ref().map(|t| (t.tile(), t.unit(), t.near()))
    }

    /// How far the other real eyes are shut, and the big one by its blink; 0 to 1.
    pub fn lids(&self) -> Vec<f64> {
        self.turn.as_ref().map_or(vec![], |t| t.lids())
    }

    pub fn shut(&self) -> f64 {
        self.turn.as_ref().map_or(0.0, |t| t.shut())
    }

    /// Pictures of real eyes: shown, of these without a stored one that was late, and not shown for that.
    pub fn pictures(&self) -> (u64, u64, u64) {
        self.turn.as_ref().map_or((0, 0, 0), |t| t.pictures())
    }

    /// The light of the `n`th other eye, its size, and the part a moving eyeball changes.
    pub fn other_tile(&self, n: usize) -> Option<crate::real::lens::Made<'_>> {
        self.turn.as_ref().and_then(|t| t.other_tile(n))
    }

    pub fn begin(&mut self, i: usize, now: f64) {
        if self.scenes[i].real().is_some() && self.opens() {
            return; // it is asked for again in a second
        }
        if self.scenes[i].real().is_some() && !self.can_turn() {
            if self.failed.insert(self.scenes[i].meta().name) {
                crate::say!("no eye turns real: there is no usable eyes.pack, or the screen has not 24 bits");
            }
            self.quiet_since = now;
            return;
        }
        self.ctx.now = now;
        (self.active, self.began) = (Some(i), now);
        self.spans.clear();
        self.gen += 1;
        let (name, hush) = (self.scenes[i].meta().name, self.scenes[i].meta().hush);
        self.ctx.state.shown.insert(name.into(), self.ctx.wall.timestamp);
        self.ctx.scenes_shown += 1;
        if let Some(swarm) = &mut self.ctx.swarm {
            swarm.shut = hush;
        }
        self.safely(i, |s, ctx| s.start(ctx));
    }

    pub fn end(&mut self, now: f64) {
        if self.real_long.take().is_some() {
            // from one beginning to the next
            self.next_real = (self.began + self.real_gap()).max(now + 30.0);
            if let Some(turn) = &mut self.turn {
                turn.rest();
            }
        }
        self.active = None;
        self.loose_new |= self.loose.iter().any(|l| !l.is_empty());
        self.loose = Default::default();
        self.gen += 1;
        self.quiet_since = now;
        if self.next_at < now + 5.0 {
            self.next_at = now + self.gap();
        }
        if let Some(swarm) = &mut self.ctx.swarm {
            swarm.shut = false;
        }
    }

    /// A joke that breaks is dropped for this run; the wallpaper goes on.
    fn safely<T>(&mut self, i: usize, call: impl FnOnce(&mut dyn Scene, &mut Ctx) -> T) -> Option<T> {
        let (scene, ctx) = (&mut self.scenes[i], &mut self.ctx);
        let out = catch_unwind(AssertUnwindSafe(|| call(scene.as_mut(), ctx))).ok();
        if out.is_none() {
            let name = scene.meta().name;
            if self.failed.insert(name) {
                crate::say!("scene '{name}' failed and is left out");
            }
            if self.active == Some(i) {
                self.end(self.ctx.now);
            }
        }
        out
    }

    // -- drawing through the scene ----------------------------------------------------------------------

    pub fn animated(&self) -> bool {
        self.active().is_some_and(|s| !s.still)
    }

    /// How long the scene has been running.
    fn t(&self, now: f64) -> f64 {
        (now - self.began).max(0.0)
    }

    pub fn target(&mut self, grid: Grid) -> Grid {
        let Some(i) = self.uses(TARGET) else { return grid };
        self.safely(i, |s, ctx| s.target(ctx, grid.clone())).unwrap_or(grid)
    }

    pub fn frame(&mut self, now: f64, mut grid: Grid) -> Grid {
        if self.active().is_some_and(|s| s.covers) {
            let span = |r: i32| usize::try_from(r).ok().and_then(|r| self.spans.get(r).copied());
            grid.retain(|(r, c), _| span(r).is_none_or(|(a, b)| c < a || c > b));
        }
        let Some(i) = self.uses(FRAME) else { return grid };
        self.ctx.now = now;
        let t = self.t(now);
        self.ctx.loose.clear();
        let Some(mut out) = self.safely(i, |s, ctx| s.frame(ctx, t, grid.clone())) else { return grid };
        self.float(0);
        let (rows, cols) = (self.ctx.rows, self.ctx.cols);
        let (r0, c0, h, w) = out.room();
        if r0 < 0 || c0 < 0 || r0 + h > rows || c0 + w > cols {
            out.retain(|(r, c), _| (0..rows).contains(&r) && (0..cols).contains(&c));
        }
        out
    }

    /// Keeps what the scene has just put between the cells.
    fn float(&mut self, of: usize) {
        if !(self.ctx.loose.is_empty() && self.loose[of].is_empty()) {
            std::mem::swap(&mut self.loose[of], &mut self.ctx.loose);
            self.loose_new = true;
        }
    }

    /// All there is between the cells, if that is new since the last call.
    pub fn floating(&mut self) -> Option<Vec<Loose>> {
        std::mem::take(&mut self.loose_new).then(|| self.loose.concat())
    }

    /// `grid` and the cells under what a scene has between them: there the small eyes step aside.
    pub fn taken(&self, grid: &Grid) -> Grid {
        let mut all = grid.clone();
        for l in self.loose.iter().flatten() {
            for pos in l.under() {
                all.put(pos, l.v);
            }
        }
        all
    }

    /// Whether a small eye that can be seen is on one of these cells and has to step aside now.
    pub fn crowds(&self, grid: &Grid) -> bool {
        let Some(swarm) = &self.ctx.swarm else { return false };
        swarm.eyes.iter().filter(|e| e.out).any(|e| e.hit(|pos| grid.contains(pos)) || e.touched(self.loose.iter().flatten()))
    }

    pub fn eye(&mut self, now: f64, grid: Grid) -> Grid {
        let grid = self.mood_cells(grid);
        let Some(i) = self.uses(EYE) else { return grid };
        let t = self.t(now);
        self.ctx.loose.clear();
        let Some(out) = self.safely(i, |s, ctx| s.eye(ctx, t, grid.clone())) else { return grid };
        self.float(1);
        if self.scenes[i].meta().covers {
            // per row, the columns from its first cell to its last
            self.spans = vec![(1, 0); self.ctx.rows.max(0) as usize];
            for ((r, c), _) in out.iter() {
                if let Some(s) = usize::try_from(r).ok().and_then(|r| self.spans.get_mut(r)) {
                    *s = if s.0 > s.1 { (c, c) } else { (s.0.min(c), s.1.max(c)) };
                }
            }
        }
        out
    }

    /// The scene shows no big eye: there is nothing to compute or to draw of it.
    pub fn no_eye(&self) -> bool {
        self.active().is_some_and(|s| s.no_eye)
    }

    /// The scene changes the eye's cells, so they are drawn at its frame rate.
    pub fn eye_moves(&self) -> bool {
        self.uses(EYE).is_some()
    }

    pub fn look(&mut self, now: f64) -> Option<(f64, f64)> {
        if let Some(i) = self.uses(LOOK) {
            let t = self.t(now);
            if let Some(Some(at)) = self.safely(i, |s, ctx| s.look(ctx, t)) {
                return Some(at);
            }
        }
        let a = now * 7.0;
        (now < self.dizzy_until).then(|| (900.0 * a.cos(), 700.0 * a.sin()))
    }

    // -- moods -------------------------------------------------------------------------------------------

    fn moods(&mut self, now: f64, dt: f64) {
        if self.level == 0 || !self.cfg.moods {
            return;
        }
        let c = &self.ctx;
        self.hot = if c.cpu >= 80.0 { (self.hot + dt).min(120.0) } else { (self.hot - 2.0 * dt).max(0.0) };
        if self.pending.contains(&"circled") {
            self.dizzy_until = now + 5.0;
        }
        self.mood = match self.hot {
            h if h >= 90.0 => Mood::Hot(3),
            h if h >= 45.0 => Mood::Hot(2),
            h if h >= 15.0 => Mood::Hot(1),
            _ if c.wall.hour >= 23 || c.wall.hour < 6 => Mood::Sleepy,
            _ => Mood::Calm,
        };
    }

    /// Clicks matter: only with weirdness on.
    pub fn feels(&self) -> bool {
        self.level > 0
    }

    /// A click on the bare desktop, (x, y) pixels on this monitor. True if an eye felt it.
    pub fn click(&mut self, now: f64, at: (f64, f64)) -> bool {
        let mut hit = self.ctx.swarm.as_mut().is_some_and(|s| s.click(now, at));
        if let Some((r, c, h, w)) = self.ctx.eye_box {
            let (cw, ch) = (self.ctx.cw as f64, self.ctx.ch as f64);
            let (rx, ry) = (w as f64 * cw / 2.0, h as f64 * ch / 2.0);
            let (x, y) = (at.0 - c as f64 * cw - rx, at.1 - r as f64 * ch - ry);
            let big = (x / rx).hypot(y / ry) < 1.0;
            if self.turning().is_some() {
                hit |= self.turn.as_mut().is_some_and(|t| t.click(now, at, big, self.level));
            } else if big {
                self.hurt.click(now);
                hit = true;
            }
        }
        hit
    }

    /// The big eye still feels a click.
    pub fn hurts(&self, now: f64) -> bool {
        now < self.hurt.until()
    }

    /// Set the eye's pupil for the scene and its lids for the mood.
    pub fn dress(&self, now: f64, eye: &mut Eye) {
        eye.pupil_shape = self.active().map_or_else(Default::default, |s| s.pupil);
        eye.lid_base = match self.mood {
            Mood::Calm => LID_BASE,
            Mood::Sleepy => 0.6,
            Mood::Hot(_) => 0.92,
        } * self.hurt.lids(now);
    }

    /// Bloodshot while the CPU is busy; with the games pack also battered, stage by stage.
    fn mood_cells(&self, mut grid: Grid) -> Grid {
        let (Mood::Hot(stage), Some((r0, c0, h, w))) = (self.mood, self.ctx.eye_box) else { return grid };
        const DRIP: Colour = hex("#8a1f1a");
        grid.for_each_mut(|(r, c), v| {
            if !GREYS.contains(&v.colour) {
                return;
            }
            if draw::hash(r, c.div_euclid(2), 0, 3) % 100 < 7 * stage as u32 {
                (v.ch, v.colour) = ('~', draw::RED);
            } else {
                v.colour = draw::mix(v.colour, draw::RED, 0.18 * stage as f64);
            }
        });
        if stage >= 2 && self.cfg.packs.contains(&"games") {
            for k in 0..3 * (stage - 1) {
                let c = c0 + 4 + (draw::hash(k, 1, 0, 9) % (w - 8).max(1) as u32) as i32;
                for i in 0..1 + (draw::hash(k, 2, 0, 9) % 4) as i32 {
                    grid.set((r0 + h * 3 / 4 + i, c), if i % 2 == 1 { '\'' } else { '|' }, DRIP);
                }
            }
        }
        grid
    }

    // -- files -------------------------------------------------------------------------------------------

    /// Save on a thread of its own. If the last time is not over yet, this time is left out.
    fn save_beside(&mut self, now: f64) {
        self.save_at = now + SAVE_EVERY;
        if self.writer.as_ref().is_some_and(|w| !w.is_finished()) {
            return;
        }
        self.written();
        let c = &mut self.ctx;
        c.state.last_seen = c.wall.timestamp;
        let (forgotten, write) = c.state.prepare(c.wall.date);
        self.writer = std::thread::Builder::new().name("save".into()).spawn(write).ok();
        if forgotten {
            self.pending.push("forgotten");
        }
    }

    /// Wait for the file that is being written.
    fn written(&mut self) {
        if let Some(w) = self.writer.take() {
            self.ctx.state.saved(w.join().unwrap_or(false));
        }
    }

    pub fn close(&mut self) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        if let Some(watch) = &mut self.watch {
            watch.close();
        }
        self.written();
        if self.t0.is_some() {
            let c = &mut self.ctx;
            c.state.last_seen = c.wall.timestamp;
            c.state.save(c.wall.date);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Date;
    use crate::weird::scene::{Whisper, FRAME, SCENE, WHISPER};

    fn engine(level: &'static str) -> Engine {
        let cfg = Config { weirdness: level, ..Config::default() };
        let path = std::env::temp_dir().join(format!("stareback-engine-{}-{level}/state.json", std::process::id()));
        Engine::with(cfg, State::load(path, day().date), Senses::new(|| 0.0), Rng::new(4))
    }

    fn day() -> Wall {
        Wall::new(Date::parse("2026-12-16").unwrap(), 15, 4, 5)
    }

    fn run(e: &mut Engine, seconds: i32) -> Vec<&'static str> {
        let mut names = Vec::new();
        let mut gen = e.gen;
        let snap = Snapshot { uptime_s: 86400.0, ..Snapshot::default() };
        for k in 0..seconds {
            e.second(k as f64, day().plus(k as f64), Some(&snap));
            if e.gen != gen {
                gen = e.gen;
                names.extend(e.active().map(|s| s.name));
            }
        }
        names
    }

    struct Broken;

    impl Scene for Broken {
        fn meta(&self) -> &Meta {
            &Meta { name: "broken", help: "", hooks: FRAME, ..SCENE }
        }
        fn frame(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
            panic!("a joke that breaks")
        }
    }

    #[test]
    fn a_panicking_scene_is_dropped_and_the_grid_kept() {
        let mut e = engine("unhinged");
        e.scenes = vec![Box::new(Broken)];
        e.begin(0, 1.0);
        let mut g = Grid::new();
        g.set((1, 1), 'x', draw::RED);
        assert_eq!(e.frame(1.1, g.clone()), g);
        assert!(e.active().is_none() && e.failed.contains("broken") && e.candidates("").is_empty());
    }

    #[test]
    fn levels_decide_how_often_and_what() {
        let quiet = run(&mut engine("subtle"), 7200).len();
        let mut e = engine("unhinged");
        let loud = run(&mut e, 7200).len();
        assert!((3..20).contains(&quiet) && loud > 3 * quiet, "{quiet} {loud}");
        assert!(run(&mut engine("off"), 600).is_empty());
        e.level = 1;
        assert!(e.scenes.iter().filter(|s| e.allowed(s.meta())).all(|s| s.meta().level == 1));
    }

    #[test]
    fn a_real_eye_has_its_own_switch_and_never_comes_by_chance_with_the_others() {
        let mut e = engine("unhinged");
        e.ctx.eye_box = Some((0, 0, 20, 43));
        let real = |e: &Engine| e.scenes.iter().filter(|s| s.meta().kind == Kind::Real && e.allowed(s.meta())).count();
        assert_eq!(real(&e), 4);
        let names: Vec<_> = e.candidates("").into_iter().map(|i| e.scenes[i].meta().name).collect();
        assert!(!names.is_empty() && !names.iter().any(|n| n.starts_with("real-")), "{names:?}");
        e.level = 1;
        assert_eq!(real(&e), 2);
        e.cfg.real_eyes = false;
        assert_eq!(real(&e), 0);
    }

    #[test]
    fn without_its_file_no_eye_turns_real() {
        let mut e = engine("unhinged");
        e.ctx.eye_box = Some((0, 0, 20, 43));
        e.turned = true; // looked for and not found
        assert!(!e.begin_real(1.0) && e.active().is_none());
        let i = e.scenes.iter().position(|s| s.meta().name == "real-glitch").unwrap();
        e.begin(i, 1.0);
        assert!(e.active().is_none() && e.failed.contains("real-glitch"));
    }

    #[test]
    fn an_eye_waits_until_its_file_is_open_and_the_wallpaper_does_not() {
        let mut e = engine("unhinged");
        e.ctx.eye_box = Some((0, 0, 20, 43));
        let (go, wait) = std::sync::mpsc::channel::<()>();
        e.opening = Some(std::thread::spawn(move || {
            wait.recv().unwrap(); // a slow disk
            let small = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/eyes-small.pack");
            Some(Turn::new(crate::real::pack::Pack::open(&small).unwrap()))
        }));
        let i = e.scenes.iter().position(|s| s.meta().name == "real-glitch").unwrap();
        e.begin(i, 1.0);
        assert!(e.active().is_none() && e.failed.is_empty() && e.opens());
        go.send(()).unwrap();
        while e.opens() {
            std::thread::yield_now();
        }
        e.begin(i, 2.0);
        assert_eq!(e.active().unwrap().name, "real-glitch");
    }

    /// The state file is written while it runs, by a thread; and a deleted one makes it forget.
    #[test]
    fn it_saves_while_it_runs_and_forgets_with_the_file() {
        let folder = std::env::temp_dir().join(format!("stareback-saves-{}", std::process::id()));
        let path = folder.join("state.json");
        let load = || State::load(path.clone(), day().date);
        let mut e = Engine::with(Config { weirdness: "off", ..Config::default() }, load(), Senses::new(|| 0.0), Rng::new(4));
        let snap = Snapshot::default();
        let written = |e: &Engine| {
            while e.writer.as_ref().is_some_and(|w| !w.is_finished()) {
                std::thread::yield_now();
            }
        };
        e.ctx.state.button = 7;
        e.second(0.0, day(), Some(&snap));
        written(&e);
        assert_eq!(load().button, 7);
        e.ctx.state.button = 8;
        e.second(1.0, day(), Some(&snap));
        written(&e);
        assert_eq!(load().button, 7, "once a minute");
        std::fs::remove_file(&path).unwrap();
        e.second(SAVE_EVERY + 1.0, day(), Some(&snap));
        written(&e);
        assert!(e.ctx.state.button == 0 && e.pending.contains(&"forgotten") && load().button == 0);
        // one is still being written when it ends: the last word wins
        e.ctx.state.button = 9;
        e.second(2.0 * SAVE_EVERY + 2.0, day(), Some(&snap));
        e.ctx.state.button = 10;
        e.close();
        assert_eq!(load().button, 10);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_event_starts_its_scene_and_a_switch_forbids_it() {
        let mut e = engine("odd");
        const BACK: Meta = Meta { name: "back", event: "return", ..WHISPER };
        e.scenes = vec![Box::new(Whisper::new(BACK, &["hello again"]))];
        e.pending.push("return");
        assert_eq!(run(&mut e, 5), ["back"]);
        assert_eq!(e.ctx.state.last_shown("back"), day().timestamp);
        e.cfg.messages = false;
        assert!(!e.allowed(e.scenes[0].meta()));
    }

    /// After hours under a window nobody wants to hear of all that happened meanwhile.
    #[test]
    fn under_a_window_only_lasting_events_wait() {
        let mut e = engine("odd");
        const BACK: Meta = Meta { name: "back", event: "return", ..WHISPER };
        const CAKE: Meta = Meta { name: "cake", event: "birthday", ..WHISPER };
        e.scenes = vec![Box::new(Whisper::new(BACK, &["hello again"])), Box::new(Whisper::new(CAKE, &["cake"]))];
        let c = &e.ctx;
        let all = crate::cover::Rect { x: 0, y: 0, w: c.cols * c.cw, h: c.rows * c.ch };
        e.cover(&[all]);
        e.pending = vec!["return", "birthday"];
        assert!(run(&mut e, 5).is_empty());
        assert_eq!(e.pending, ["birthday"]);
        e.cover(&[]);
        assert_eq!(run(&mut e, 5), ["cake"]);
    }

    #[test]
    fn a_busy_cpu_makes_the_eye_bloodshot() {
        let mut e = engine("odd");
        e.ctx.eye_box = Some((0, 0, 20, 43));
        let snap = Snapshot { cpu: 95.0, ..Snapshot::default() };
        for k in 0..100 {
            e.second(k as f64, day().plus(k as f64), Some(&snap));
        }
        assert_eq!(e.mood, Mood::Hot(3));
        let g: Grid = (0..200).map(|c| ((0, c), crate::grid::cell('#', GREYS[1]))).collect();
        let red = e.mood_cells(g);
        assert!(red.iter().any(|(_, v)| v.ch == '~') && red.iter().any(|(_, v)| v.ch == '|'));
    }
}
