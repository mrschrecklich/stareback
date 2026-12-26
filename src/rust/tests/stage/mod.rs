//! A wallpaper without a window: the layout, the eye and the
//! engine, on a clock we turn. A fixed fastfetch card and a fixed PC, so two runs are the same.
#![allow(dead_code)] // each program that includes this uses a part of it
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use stareback::config::Config;
use stareback::eye::{Eye, EyeShape};
use stareback::grid::{round, Grid, Loose};
use stareback::livestats::Snapshot;
use stareback::rng::Rng;
use stareback::schedule::{Date, Wall};
use stareback::sysinfo::{dominant_colour, parse_ansi, parse_info, Info};
use stareback::views::{card_panel, content_size, logo_box, Layout, Panel};
use stareback::weird::engine::Engine;
use stareback::weird::scene::Meta;
use stareback::weird::senses::Senses;
use stareback::weird::state::State;
use stareback::weird::usage::{Report, Seen, Usage};

pub const SNAP: Snapshot =
    Snapshot { cpu: 34.0, mem_used_kib: 12 << 20, mem_total_kib: 32 << 20, uptime_s: 5.0 * 86400.0, load: [1.2, 0.9, 0.7] };

/// 2026-12-16 15:04:05, a Wednesday.
pub fn when() -> Wall {
    Wall::new(Date { year: 2026, month: 12, day: 16 }, 15, 4, 5)
}

pub fn info() -> Info {
    let (title, lines) = parse_info(include_str!("../../../../tests/fixtures/ff-info-pipe.txt"));
    let logo = parse_ansi(include_str!("../../../../tests/fixtures/ff-logo-ubuntu.ansi"));
    let accent = dominant_colour(&logo);
    Info { title, lines, logo, accent }
}

pub struct Stage {
    pub info: Info,
    pub cw: i32,
    pub ch: i32,
    pub cols: i32,
    pub rows: i32,
    pub panel: Panel,
    pub layout: Layout,
    pub eye: Eye,
    pub engine: Engine,
    pub pointer: (f64, f64),
    pub loose: Vec<Loose>, // what the scene has between the cells
    pub fps: Option<f64>, // other than the scene's own
    folder: PathBuf,
}

/// What a frame shows, and when.
pub struct Shot {
    pub t: f64,
    pub text: Grid, // with what the scene has between the cells
    pub eye: Grid,
}

impl Stage {
    pub fn new(width: i32, height: i32, (cw, ch): (i32, i32), set: impl FnOnce(&mut Config)) -> Stage {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("stareback-stage-{}-{n}", std::process::id()));
        let info = info();
        let (cols, rows) = (width / cw, height / ch);
        let panel = card_panel(&info);
        let panels = [panel.clone()];
        let layout = Layout::fit(cols, rows, &info, &panels, true);
        let (w, h) = logo_box(&info, true);
        let mut cfg = Config::default();
        set(&mut cfg);
        let eye = Eye::new(EyeShape::new(w, h, ch as f64 / cw as f64), info.accent, cfg.bg);
        let state = State::load(folder.join("state.json"), when().date);
        let mut engine = Engine::with(cfg, state, Senses::new(|| 0.0), Rng::new(4));
        let c = &mut engine.ctx;
        let mut usage = Usage::new(&mut c.state, "", true);
        let seen = Seen { app: "firefox".into(), ..Seen::default() };
        usage.report(&Report { keys: 40, clicks: 9, seen }, &mut c.state, 0.0);
        c.usage = Some(usage);
        (c.state.today.keys, c.state.today.clicks, c.state.today.metres) = (9412, 2210, 812.0);
        let (all_w, all_h) = content_size(&info, &panels, true);
        let (row0, col0) = (layout.row0, layout.col0);
        engine.place(&info, (cols, rows), (cw, ch), Some((row0, col0, h, w)), (row0, col0, all_h, all_w));
        engine.show_panel(&panel, row0, col0 + layout.panel_col, "card");
        let pointer = (width as f64 * 0.7, height as f64 * 0.35);
        engine.second(0.0, when(), Some(&SNAP));
        let c = &mut engine.ctx;
        (c.app, c.app_name, c.away) = ("browser".into(), "firefox".into(), 2400.0);
        Stage { info, cw, ch, cols, rows, panel, layout, eye, engine, pointer, loose: vec![], fps: None, folder }
    }

    /// The text without any scene.
    pub fn base(&self) -> Grid {
        self.layout.grid(&self.info, &self.panel, false)
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.engine.scenes.iter().position(|s| s.meta().name == name)
    }

    /// Plays scene number `i`; `see` gets the frames at these shares (rising) of its length.
    pub fn play(&mut self, i: usize, shares: impl IntoIterator<Item = f64>, mut see: impl FnMut(&Stage, Shot)) {
        let meta: Meta = *self.engine.scenes[i].meta();
        let (lay, base) = (self.layout, self.base());
        self.engine.begin(i, 10.0);
        let mut due = shares.into_iter().map(|s| s * meta.length).peekable();
        let mut t = 0.0;
        while let Some(&at) = due.peek() {
            let now = 10.0 + t;
            self.engine.ctx.wall = when().plus(t);
            self.engine.pointer(now, self.pointer.0, self.pointer.1);
            let dx = self.pointer.0 - (lay.col0 as f64 + self.eye.shape.width as f64 / 2.0) * self.cw as f64;
            let dy = self.pointer.1 - (lay.row0 as f64 + self.eye.shape.height as f64 / 2.0) * self.ch as f64;
            let (x, y) = self.engine.look(now).unwrap_or((dx, dy));
            self.eye.step(now, x, y);
            self.engine.dress(now, &mut self.eye);
            let eye = self.engine.eye(now, self.eye.grid(lay.col0, lay.row0));
            let text = self.engine.target(base.clone());
            let mut text = self.engine.frame(now, text);
            if let Some(new) = self.engine.floating() {
                self.loose = new;
            }
            let taken = self.engine.taken(&text);
            for l in &self.loose {
                let at = (round(l.row), round(l.col)); // to the nearest cell
                if (0..self.rows).contains(&at.0) && (0..self.cols).contains(&at.1) {
                    text.put(at, l.v);
                }
            }
            let c = &mut self.engine.ctx;
            if let Some(swarm) = &mut c.swarm {
                swarm.step(now, c.pointer, c.uptime, Some(&taken), |_, _| ());
            }
            if t >= at {
                see(self, Shot { t, text, eye });
                due.next();
            }
            let next = t + 1.0 / self.fps.unwrap_or(meta.fps());
            t = due.peek().map_or(next, |d| if *d > t { next.min(*d) } else { next });
        }
        self.engine.end(10.0 + t);
        self.loose.clear();
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}
