//! Draws the morphing views on the desktop window: the program's one loop.
//!
//! Every timed job runs from `tick`, at deadlines on the monotonic clock; between ticks the
//! program sleeps in `Waker::wait`.
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Receiver, Sender};

use crate::config::Config;
use crate::cover::{cells_show, Rect};
use crate::display::{fit_font_size, list_monitors, pick_monitor, Monitor};
use crate::eye::{Eye, EyeShape, LID_BASE};
use crate::font::Font;
use crate::grid::Grid;
use crate::livestats::{LiveStats, Snapshot};
use crate::morph::{Mode, Morph};
use crate::paint::{self, Error, Layer, Painter, Strip};
use crate::real::pack;
use crate::real::lens::Part;
use crate::real::turn::Real;
use crate::schedule::{mono, unix_now, Date, Schedule, Wall};
use crate::screen::Saver;
use crate::sysinfo::{self, Info};
use crate::views::{self, Layout, Panel};
use crate::wake::{nudge, stopped, Waker};
use crate::weird::engine::Engine;
use crate::weird::facts::{you_panel, WIDTH as YOU_WIDTH};
use crate::weird::scene::Area;
use crate::weird::swarm;

const REAL_FPS: f64 = 60.0; // of the real eye while it moves
const LOWER_EVERY: f64 = 5.0; // seconds between lower() calls
const SCREEN_EVERY: f64 = 5.0; // seconds between blanked-screen checks
const COVER_EVERY: f64 = 2.0; // seconds between looks at the windows, if no change was told
const COVER_PACE: f64 = 0.05; // and at least between two when they are moved about
const NEVER: f64 = f64::INFINITY;

/// What only the command line can say.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Extra {
    pub duration: Option<f64>,
    pub simulate_pointer: bool,
}

/// The monotonic times the jobs are due at.
struct Due {
    data: f64,
    frame: f64, // a morph's next frame
    scene: f64, // a scene's next frame
    eye: f64,
    swarm: f64,
    pointer: f64, // only used when no eye asks for the cursor
    lower: f64,
    screen: f64,
    info: f64,
    cover: f64,
}

pub struct Background {
    cfg: Config,
    extra: Extra,
    monitor: Monitor,
    paint: Painter,
    waker: Waker,
    saver: Saver,
    news: (Sender<Info>, Receiver<Info>), // from the thread that runs fastfetch
    info: Info,
    layout: Layout,
    eye: Option<Eye>,
    eye_shown: bool, // the layer holds an eye
    eye_rests: bool, // it was drawn at rest where it is now
    lit: bool,       // a real eye is on the screen, or what is left of it
    schedule: Schedule,
    morph: Morph,
    stats: LiveStats,
    view: Option<usize>,
    stale: bool, // the panel must be built anew even if its view shows nothing live
    dirty: bool,
    weird: Option<Engine>, // None: nothing odd is switched on
    weird_gen: u64,        // the engine's scene count last drawn
    placed: bool,          // the engine knows the layout
    facts_at: f64,         // when the "you" view last got new facts
    scene_grid: Option<Grid>, // what a running scene last put on the screen
    mood: crate::weird::engine::Mood,
    count_from: f64, // keys the helper reports before this were typed at the lock screen
    solid: Vec<Rect>, // what windows cover of the wallpaper, in its pixels
    looked: f64,      // when that was asked last
    eye_missed: bool, // the eye was covered and has stood still since
    eye_out: bool,    // a scene has drawn on the eye's layer beyond the eye's box
    reach: (i32, i32), // rows and columns the layout reserves
    text_out: bool,   // the text last drawn may be outside the panel's place
    paused: bool, // screen locked or blanked: draw nothing, sample nothing
    t0: f64,
    due: Due,
    pub frames: u64, // frames actually drawn
    pub eye_frames: u64,
    pub slowest: f64, // seconds the longest frame with a real eye took
    pub gap: f64,     // and the longest time between two of them
    real_frame: bool, // one was drawn just now
    moved: Option<f64>, // the last frame of a scene that moves; its gaps count too
}

/// Every view at its widest, so the layout never moves when values grow.
fn probe_panels(info: &Info, with_you: bool) -> Vec<Panel> {
    let probe = Snapshot { cpu: 100.0, mem_used_kib: 1, mem_total_kib: 1, uptime_s: 1e7, load: [99.99; 3] };
    let then = Wall::new(Date { year: 2026, month: 12, day: 31 }, 23, 59, 59);
    let mut panels = vec![
        views::card_panel(info),
        views::hardware_panel(info),
        views::stats_panel(info, Some(&probe), &[], &[], &then),
    ];
    if with_you {
        let blank = " ".repeat(YOU_WIDTH as usize);
        panels.push(vec![vec![views::piece(0, blank, views::FG)]; 12]);
    }
    panels
}

impl Background {
    pub fn new(cfg: Config, extra: Extra, mut weird: Option<Engine>) -> Result<Background, Error> {
        let waker = Waker::new()?;
        // fastfetch takes a while: it runs while the window is made ready
        let news = channel();
        collect(&cfg, news.0.clone());
        let (conn, screen) = paint::connect()?;
        let root = x11rb::connection::Connection::setup(&conn).roots[screen].root;
        let monitor = pick_monitor(&list_monitors(&conn, root)?, &cfg.monitor)?;
        let dpi = paint::dpi(&conn, screen)?;
        let info = accented(&cfg, news.1.recv_timeout(std::time::Duration::from_secs(25)).unwrap_or_else(|_| sysinfo::fallback()));
        let panels = probe_panels(&info, cfg.views.contains(&"you"));
        let (cols, rows) = views::content_size(&info, &panels, cfg.eye);
        let font = Font::new(&cfg.font, cfg.font_size, dpi, |measure| {
            fit_font_size(cols, rows, monitor.width, monitor.height, measure)
        })?;
        let paint = Painter::new(conn, screen, &monitor, font, cfg.bg)?;
        if let Some(w) = weird.as_mut().filter(|_| !paint.has_light()) {
            w.no_light();
        }
        if weird.as_ref().is_some_and(|w| w.feels()) {
            if let Err(e) = paint.listen() {
                crate::say!("eyes will not feel clicks: {e}");
            }
        }
        let bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
        let now = mono();
        let mut b = Background {
            schedule: Schedule { period: cfg.period, fps: cfg.fps, count: cfg.views.len() },
            due: Due {
                data: now,
                frame: now,
                scene: now,
                eye: if cfg.eye { now } else { NEVER },
                swarm: if weird.is_some() { now + 1.2 } else { NEVER },
                pointer: if weird.is_some() && !cfg.eye { now } else { NEVER },
                lower: now + 0.2,
                screen: now + 1.0,
                info: now + cfg.info_refresh,
                cover: now,
            },
            cfg,
            extra,
            monitor,
            paint,
            waker,
            saver: Saver::new(bus),
            news,
            info: info.clone(),
            layout: Layout::default(),
            eye: None,
            eye_shown: false,
            eye_rests: false,
            lit: false,
            morph: Morph::default(),
            stats: LiveStats::default(),
            view: None,
            stale: true,
            dirty: false,
            weird,
            weird_gen: 0,
            placed: false,
            facts_at: f64::NEG_INFINITY,
            scene_grid: None,
            mood: crate::weird::engine::Mood::Calm,
            count_from: now,
            solid: vec![],
            looked: f64::NEG_INFINITY,
            eye_missed: false,
            eye_out: false,
            reach: (0, 0),
            text_out: true,
            paused: false,
            t0: now,
            frames: 0,
            eye_frames: 0,
            slowest: 0.0,
            real_frame: false,
            moved: None,
            gap: 0.0,
        };
        b.set_info(info);
        Ok(b)
    }

    /// Pictures of real eyes: shown, of these incomplete, held back.
    pub fn pictures(&self) -> (u64, u64, u64) {
        self.weird.as_ref().map_or((0, 0, 0), |w| w.pictures())
    }

    /// Cells drawn so far.
    pub fn updates(&self) -> u64 {
        self.paint.updates
    }

    /// A cell's size in pixels.
    pub fn cell(&self) -> (i32, i32) {
        self.paint.cell()
    }

    // -- what windows cover ----------------------------------------------------------------------------

    /// Look at the windows again. What comes to light is due at once.
    fn look_at_windows(&mut self, now: f64) -> Result<(), Error> {
        (self.looked, self.due.cover) = (now, now + COVER_EVERY);
        let m = &self.monitor;
        let whole = Rect { x: m.x, y: m.y, w: m.width, h: m.height };
        let here = |r: Rect| r.meet(whole).map(|r| Rect { x: r.x - m.x, y: r.y - m.y, ..r });
        let solid: Vec<Rect> = self.paint.covered()?.into_iter().filter_map(here).collect();
        if solid == self.solid {
            return Ok(());
        }
        let was = self.text_shows();
        self.solid = solid;
        if let Some(w) = &mut self.weird {
            w.cover(&self.solid);
        }
        if !was && self.text_shows() {
            (self.dirty, self.stale) = (true, true);
            (self.due.data, self.due.frame, self.due.scene) = (now, now, now);
        }
        if self.eye.is_some() {
            self.due.eye = self.due.eye.min(now);
        }
        if self.due.swarm < NEVER {
            self.due.swarm = self.due.swarm.min(now);
        }
        Ok(())
    }

    fn shows(&self, area: Area) -> bool {
        cells_show(area, self.paint.cell(), (self.monitor.width, self.monitor.height), &self.solid)
    }

    /// Whether anything of the text can be seen: of the panel, or of all the screen if a scene has written on it.
    fn text_shows(&self) -> bool {
        let lay = self.layout;
        let (rows, cols) = (self.reach.0, self.reach.1);
        if self.text_out || self.weird.as_ref().is_some_and(|w| w.active().is_some()) {
            let (cols, rows) = self.paint.size();
            return self.shows((0, 0, rows, cols));
        }
        // without an eye the logo is text too
        let left = if self.eye.is_some() { lay.panel_col } else { 0 };
        self.shows((lay.row0, lay.col0 + left, rows, cols - left))
    }

    // -- data --------------------------------------------------------------------------------------

    fn set_info(&mut self, info: Info) {
        let (cols, rows) = self.paint.size();
        let panels = probe_panels(&info, self.cfg.views.contains(&"you"));
        self.layout = Layout::fit(cols, rows, &info, &panels, self.cfg.eye);
        let (w, h) = views::content_size(&info, &panels, self.cfg.eye);
        self.reach = (h, w);
        if self.cfg.eye {
            let (w, h) = views::logo_box(&info, true);
            let same = self.eye.as_ref().is_some_and(|e| (e.shape.width, e.shape.height) == (w, h));
            if !same {
                let (cw, ch) = self.paint.cell();
                let mut eye = Eye::new(EyeShape::new(w, h, ch as f64 / cw as f64), info.accent, self.cfg.bg);
                if let Some(old) = self.eye.take() {
                    eye.events = old.events; // keep the blink rhythm across a re-layout
                }
                self.eye = Some(eye);
            }
        }
        self.info = info;
        self.eye_rests = false; // draw the eye where the layout now puts it
        self.placed = false; // and tell the weird part
        self.stale = true;
    }

    fn panel(&self, name: &str, wall: &Wall) -> Panel {
        match (name, &self.weird) {
            ("hardware", _) => views::hardware_panel(&self.info),
            ("stats", _) => {
                let hist = |h: &std::collections::VecDeque<f64>| h.iter().copied().collect::<Vec<_>>();
                let (cpu, mem) = (hist(&self.stats.cpu_hist), hist(&self.stats.mem_hist));
                views::stats_panel(&self.info, self.stats.last.as_ref(), &cpu, &mem, wall)
            }
            ("you", Some(w)) => you_panel(&self.info, &w.fact_lines()),
            _ => views::card_panel(&self.info), // also for "you" when the weird part has failed
        }
    }

    fn data_tick(&mut self, now: f64) {
        self.stats.sample();
        let mut view = self.schedule.view_at(now - self.t0);
        let busy = self.weird.as_ref().is_some_and(|w| w.active().is_some());
        if let Some(shown) = self.view.filter(|_| busy) {
            view = shown; // the next view waits until the scene is over
        }
        let name = self.cfg.views[view];
        let new_view = Some(view) != self.view;
        if !new_view && !self.stale && self.weird.is_none() && name != "stats" {
            return; // the same text as a second ago
        }
        if let Some(w) = self.weird.as_mut().filter(|_| name == "you" && !busy) {
            if new_view || now - self.facts_at >= self.schedule.period {
                self.facts_at = now;
                w.new_facts(); // other facts each time, also if it is the only view
            }
        }
        let wall = Wall::at(unix_now());
        let panel = self.panel(name, &wall);
        (self.view, self.stale) = (Some(view), false);
        let lay = self.layout;
        let mut grid = lay.grid(&self.info, &panel, self.eye.is_none());
        if !self.placed {
            self.placed = true;
            self.place_weird();
        }
        if let Some(w) = &mut self.weird {
            w.show_panel(&panel, lay.row0, lay.col0 + lay.panel_col, name);
            w.second(now, wall, self.stats.last.as_ref());
            if w.gen != self.weird_gen {
                // a scene has just started or ended
                self.weird_gen = w.gen;
                if let Some(g) = self.scene_grid.take() {
                    self.morph.show(g); // back from where the scene left off
                }
                self.dirty = true;
                self.eye_rests = false;
                (self.due.eye, self.due.frame, self.due.scene) = (now.min(self.due.eye), now, now);
            }
            grid = w.target(grid);
        }
        if !self.text_shows() {
            self.morph.show(grid); // as it would be by now, without the way there
            self.dirty = true;
            return;
        }
        let mode = if new_view { Mode::View } else { Mode::Live };
        if self.morph.set_target(&grid, now, mode, |pos| lay.is_instant(&panel, pos)) > 0 {
            self.dirty = true;
            self.due.frame = now;
        }
    }

    /// Lower the window, check for a blanked screen, run fastfetch again: each when it is due,
    /// also while paused (the screen check is what unpauses).
    fn side_jobs(&mut self, now: f64) -> Result<(), Error> {
        if now >= self.due.lower {
            self.due.lower = now + LOWER_EVERY;
            self.paint.lower()?;
        }
        if now >= self.due.screen {
            self.due.screen = now + SCREEN_EVERY;
            self.saver.ask();
        }
        if now >= self.due.info {
            self.due.info = now + self.cfg.info_refresh;
            collect(&self.cfg, self.news.0.clone());
        }
        if let Ok(info) = self.news.1.try_recv() {
            self.set_info(accented(&self.cfg, info));
        }
        Ok(())
    }

    // -- the weird part ------------------------------------------------------------------------------

    /// Tell it where things are: the eye's box and all the layout reserves.
    fn place_weird(&mut self) {
        let Some(w) = &mut self.weird else { return };
        let lay = self.layout;
        let panels = probe_panels(&self.info, self.cfg.views.contains(&"you"));
        let (cols, rows) = views::content_size(&self.info, &panels, self.cfg.eye);
        let eye: Option<Area> = self.eye.as_ref().map(|e| (lay.row0, lay.col0, e.shape.height, e.shape.width));
        w.place(&self.info, self.paint.size(), self.paint.cell(), eye, (lay.row0, lay.col0, rows, cols));
    }

    /// It failed outside a scene: go on as the plain wallpaper.
    fn drop_weird(&mut self, now: f64) {
        crate::say!("the weird part failed and is off until the next start");
        if let Some(mut w) = self.weird.take() {
            let _ = catch_unwind(AssertUnwindSafe(|| w.close()));
        }
        self.paint.wipe();
        let _ = self.paint.float(&[]);
        self.unlight();
        if let Some(g) = self.scene_grid.take() {
            self.morph.show(g);
        }
        if std::mem::take(&mut self.eye_out) {
            // the eye may be under a window and not drawn for long, but not all a scene drew is
            self.paint.show(Layer::Eye, &Grid::new());
        }
        if let Some(eye) = &mut self.eye {
            (eye.pupil_shape, eye.lid_base) = (Default::default(), LID_BASE);
        }
        (self.dirty, self.stale, self.eye_rests) = (true, true, false);
        (self.due.data, self.due.frame) = (now, now);
        (self.due.swarm, self.due.pointer) = (NEVER, NEVER);
        self.due.eye = if self.cfg.eye { now } else { NEVER };
    }

    /// The small eyes: at the eye's frame rate while the cursor or one of them moves, else 3 times
    /// a second. Only the cells of the eyes that look another way are touched. It asks for the cursor itself: the
    /// big eye does so only 5 times a second while it rests, which it also does under a moving
    /// cursor once it looks as far to the side as it can.
    fn swarm_tick(&mut self, now: f64) -> Result<(), Error> {
        if self.weird.as_ref().and_then(|w| w.ctx.swarm.as_ref()).is_some_and(|s| !s.fresh() && !s.seen()) {
            self.due.swarm = now + 1.0;
            return Ok(());
        }
        let at = match self.weird.as_ref().and_then(|w| w.ctx.swarm.as_ref()) {
            Some(_) => self.pointer(now, self.eye_centre())?,
            None => (0.0, 0.0),
        };
        let at = (at.0 - self.monitor.x as f64, at.1 - self.monitor.y as f64);
        let Some(w) = &mut self.weird else { return Ok(()) };
        let taken = self.scene_grid.as_ref().map(|g| w.taken(g));
        let Some(sw) = &mut w.ctx.swarm else {
            self.due.swarm = if w.cfg.eyes == "one" { NEVER } else { now + 1.0 };
            return Ok(());
        };
        let paint = &mut self.paint;
        if sw.fresh() {
            paint.wipe(); // nothing of an older one may stay
        }
        let mut drawn = Ok(());
        let next = sw.step(now, at, w.ctx.uptime, taken.as_ref(), |n, e| {
            paint.patch(Layer::Swarm, e.area(), &e.grid());
            if let Err(e) = paint.pupil(n, e.pupil(), swarm::PUPIL) {
                drawn = Err(e);
            }
        });
        let frame = now + 1.0 / self.cfg.eye_fps;
        self.due.swarm = if w.senses.idle(now) < 1.0 { frame } else { next.max(frame) };
        drawn
    }

    // -- the eye ---------------------------------------------------------------------------------------

    /// The cursor on the whole desktop, in screen pixels. `--simulate-pointer` moves a virtual
    /// cursor around the eye on a looping path instead, so a cost measurement never moves the
    /// real one.
    fn pointer(&self, now: f64, centre: (f64, f64)) -> Result<(f64, f64), Error> {
        if self.extra.simulate_pointer {
            let t = now - self.t0;
            return Ok((centre.0 + 1100.0 * (t * 0.9).cos(), centre.1 + 500.0 * (t * 1.3).sin()));
        }
        self.paint.pointer()
    }

    /// The big eye's centre on the whole desktop, in screen pixels; without one, the monitor's.
    fn eye_centre(&self) -> (f64, f64) {
        let (cw, ch) = self.paint.cell();
        let (m, lay) = (&self.monitor, self.layout);
        let (x, y) = match &self.eye {
            Some(e) => (
                (lay.col0 as f64 + e.shape.width as f64 / 2.0) * cw as f64,
                (lay.row0 as f64 + e.shape.height as f64 / 2.0) * ch as f64,
            ),
            None => (m.width as f64 / 2.0, m.height as f64 / 2.0),
        };
        (m.x as f64 + x, m.y as f64 + y)
    }

    /// Step the eye toward the cursor; shade and draw it only while it moves, and once more when
    /// it comes to rest. At rest it only polls the cursor, 5 times a second.
    fn eye_tick(&mut self, now: f64) -> Result<(), Error> {
        let lay = self.layout;
        if self.eye.is_none() {
            self.due.eye = now + 1.0; // keep looking: a later refresh may bring room back
            if std::mem::take(&mut self.eye_shown) {
                self.paint.show(Layer::Eye, &Grid::new());
            }
            self.unlight();
            return Ok(());
        }
        let (mx, my) = (self.monitor.x as f64, self.monitor.y as f64);
        let (cx, cy) = self.eye_centre();
        let scene_fps = self.weird.as_ref().and_then(|w| w.active()).map(|s| s.fps());
        // a scene that draws the eye may do so anywhere
        let far = self.weird.as_ref().is_some_and(|w| w.eye_moves()).then(|| self.paint.size());
        let seen = self.eye.as_ref().is_some_and(|e| {
            let own = (lay.row0, lay.col0, e.shape.height, e.shape.width);
            self.shows(far.map_or(own, |(cols, rows)| (0, 0, rows, cols)))
        });
        if !seen && self.weird.is_none() {
            (self.eye_missed, self.eye_rests, self.due.eye) = (true, false, now + 1.0);
            return Ok(());
        }
        let (x, y) = self.pointer(now, (cx, cy))?;
        let Some(eye) = &mut self.eye else { return Ok(()) };
        let t = now - self.t0;
        let mut to = (x - cx, y - cy);
        if let Some(w) = &mut self.weird {
            w.pointer(now, x - mx, y - my);
            if let Some(real) = w.real(now, to, (eye.yaw.pos, eye.pitch.pos)) {
                // the character eye goes on from where the real one looks
                (eye.yaw.pos, eye.yaw.vel, eye.pitch.pos, eye.pitch.vel) = (real.gaze.0, 0.0, real.gaze.1, 0.0);
                eye.events.postpone(t + 1.0);
                (self.eye_shown, self.eye_rests, self.lit, self.eye_out) = (true, false, true, true);
                self.eye_frames += 1;
                self.real_frame = true;
                // sixty a second, whatever a frame takes
                self.due.eye = (self.due.eye + 1.0 / REAL_FPS).max(now + 0.001);
                if real.unseen {
                    (self.due.eye, self.real_frame) = (now + 0.25, false); // only its time runs on
                }
                return self.show_real(&real);
            }
            if !seen {
                // the cursor was asked for the weird part's sake
                (self.eye_missed, self.eye_rests, self.due.eye) = (true, false, now + 0.2);
                self.unlight();
                if std::mem::take(&mut self.eye_out) {
                    self.paint.show(Layer::Eye, &Grid::new()); // what a scene left beside the window
                }
                return Ok(());
            }
            if w.no_eye() {
                // the scene still wants the cursor, at its own rate
                (self.eye_missed, self.eye_rests, self.eye_out) = (true, false, false);
                self.due.eye = now + 1.0 / scene_fps.unwrap_or(self.cfg.eye_fps);
                self.unlight();
                if std::mem::take(&mut self.eye_shown) {
                    self.paint.show(Layer::Eye, &Grid::new());
                }
                return Ok(());
            }
            to = w.look(now).unwrap_or(to);
            w.dress(now, eye);
            self.eye_rests &= !w.hurts(now);
            if w.mood != self.mood {
                self.mood = w.mood;
                self.eye_rests = false;
            }
        }
        if std::mem::take(&mut self.eye_missed) {
            eye.catch_up(t, to.0, to.1);
        }
        eye.step(t, to.0, to.1);
        let scene = self.weird.as_ref().is_some_and(|w| w.eye_moves());
        let hurts = self.weird.as_ref().is_some_and(|w| w.hurts(now));
        let busy = eye.busy() || scene || hurts;
        if busy || !self.eye_rests {
            let mut grid = eye.grid(lay.col0, lay.row0);
            if let Some(w) = &mut self.weird {
                grid = w.eye(now, grid);
            }
            self.paint.show(Layer::Eye, &grid);
            if std::mem::take(&mut self.lit) {
                self.paint.dark(0);
            }
            self.eye_frames += 1;
            (self.eye_shown, self.eye_rests, self.eye_out) = (true, !busy, scene);
        }
        let mut fps = if busy { self.cfg.eye_fps } else { 5.0 };
        if let Some(own) = scene_fps.filter(|_| scene) {
            fps = if hurts || eye.busy() { fps.max(own) } else { own };
        }
        // from the time it was due, so a frame's own cost does not add up
        let next = (self.due.eye + 1.0 / fps).max(now + 0.001).min(now + 1.0 / fps);
        self.due.eye = next.min((eye.next_wake(t, self.cfg.eye_fps) + self.t0).max(now + 0.001));
        Ok(())
    }

    /// A mouse button was pressed somewhere: an eye feels it if nothing but the wallpaper was there.
    fn click(&mut self) -> Result<(), Error> {
        let (mx, my) = (self.monitor.x as f64, self.monitor.y as f64);
        if self.paused || !self.weird.as_ref().is_some_and(|w| w.feels()) {
            return Ok(());
        }
        let Some((x, y)) = self.paint.bare()? else { return Ok(()) };
        let now = mono();
        if let Some(w) = &mut self.weird {
            if w.click(now, (x - mx, y - my)) {
                (self.due.eye, self.due.swarm, self.eye_rests) = (self.due.eye.min(now), self.due.swarm.min(now), false);
            }
        }
        Ok(())
    }

    fn unlight(&mut self) {
        if std::mem::take(&mut self.lit) {
            self.paint.dark(0);
        }
    }

    /// A frame of the real eye: its characters, its light under them, and torn strips.
    fn show_real(&mut self, real: &Real) -> Result<(), Error> {
        if real.new == Some(Part::All) {
            self.paint.show(Layer::Eye, &real.cells);
        }
        let Some((tile, unit, near)) = self.weird.as_ref().and_then(|w| w.tile()) else { return Ok(()) };
        let (cw, ch) = self.paint.cell();
        let (x, y) = self.eye_centre();
        let centre = (x - self.monitor.x as f64, y - self.monitor.y as f64);
        match real.light {
            Some(zoom) => {
                let (size, scale) = ((pack::W, pack::H), 2.0 * unit * zoom);
                match real.new {
                    Some(Part::All) => self.paint.light(0, tile, size, centre, scale, real.area, &real.cover)?,
                    Some(Part::Ball) => self.paint.relight(0, tile, near, centre, scale)?,
                    None => {}
                }
            }
            None => self.paint.dark(0),
        }
        // the others are only light
        for (n, o) in real.others.iter().enumerate() {
            match o.lit.then(|| self.weird.as_ref().and_then(|w| w.other_tile(n))).flatten() {
                Some((tile, size, near)) => match o.new {
                    Some(Part::All) => {
                        let cover = vec![false; (o.area.2 * o.area.3) as usize];
                        self.paint.light(n + 1, tile, size, o.centre, o.unit * (2 * pack::W / size.0) as f64, o.area, &cover)?;
                    }
                    Some(Part::Ball) => self.paint.relight(n + 1, tile, near, o.centre, o.unit * (2 * pack::W / size.0) as f64)?,
                    None => {}
                },
                None => self.paint.shade(n + 1),
            }
        }
        if real.others.is_empty() {
            self.paint.dark(1);
        }
        // left of the panel, as far as the light goes
        let (lay, half) = (self.layout, (470.0 * unit) as i32);
        let (x0, x1) = (centre.0 as i32 - half, ((lay.col0 + lay.panel_col) * cw).min(centre.0 as i32 + half));
        let strip = |t: &crate::real::turn::Tear| Strip {
            x: x0,
            y: centre.1 as i32 + t.row * ch,
            w: x1 - x0,
            h: t.halves * ch / 2,
            by: t.by * cw,
            red: cw / 2,
        };
        self.paint.tear(real.tears.iter().map(strip).collect());
        Ok(())
    }

    // -- the loop --------------------------------------------------------------------------------------

    fn text_frame(&mut self, now: f64) {
        if !self.text_shows() {
            (self.due.scene, self.due.frame, self.moved) = (now + 1.0, now + 1.0, None);
            return;
        }
        let scene = self.weird.as_ref().filter(|w| w.animated()).and_then(|w| w.active()).map(|s| s.fps());
        if let Some(fps) = scene {
            if now < self.due.scene {
                return;
            }
            if fps < REAL_FPS {
                self.moved = None;
            } else if let Some(last) = self.moved.replace(now) {
                self.gap = self.gap.max(now - last);
            }
            self.due.scene = (self.due.scene + 1.0 / fps).max(now + 0.001).min(now + 1.0 / fps);
            let grid = self.morph.grid(now);
            if let Some(w) = &mut self.weird {
                let grid = w.frame(now, grid);
                self.paint.show(Layer::Text, &grid);
                if self.due.swarm > now && w.crowds(&grid) {
                    self.due.swarm = now; // while the cursor rests they look only three times a second
                }
                self.scene_grid = Some(grid);
            }
            self.text_out = true;
            self.dirty = self.morph.animating(now);
        } else {
            self.moved = None;
            let animating = self.morph.animating(now);
            if !(animating || self.dirty) || now < self.due.frame {
                return;
            }
            self.paint.show(Layer::Text, &self.morph.grid(now));
            self.dirty = animating; // one more frame after the last change settles
            self.text_out = animating || self.weird.as_ref().is_some_and(|w| w.active().is_some());
            // between the glyphs' changes all frames would be the same
            self.due.frame = (now + 1.0 / self.schedule.fps).max(self.morph.next_change(now));
        }
        self.frames += 1;
    }

    fn tick(&mut self, now: f64) -> Result<(), Error> {
        self.side_jobs(now)?;
        self.saver.read();
        let was_paused = std::mem::replace(&mut self.paused, self.saver.active);
        if self.paused || was_paused {
            self.count_from = now + 1.5; // the helper tells once a second: its next line is old
        }
        if now < self.count_from {
            if let Some(w) = &mut self.weird {
                w.skip(); // typed at the lock screen: not counted
            }
        }
        if self.paused {
            (self.due.data, self.moved) = (now + 1.0, None);
            return Ok(());
        }
        if was_paused {
            self.due.cover = now;
        }
        if now >= self.due.cover {
            self.look_at_windows(now)?;
        }
        if now >= self.due.data || was_paused {
            self.data_tick(now);
            self.due.data = Schedule::data_due(mono(), unix_now());
        }
        self.text_frame(now);
        if now >= self.due.eye {
            self.eye_tick(now)?;
        }
        if let Some(loose) = self.weird.as_mut().and_then(|w| w.floating()) {
            self.paint.float(&loose)?;
        }
        if self.weird.is_some() {
            if now >= self.due.pointer {
                // no eye asks for the cursor: do it here
                self.due.pointer = now + 0.2;
                let (x, y) = self.paint.pointer()?;
                let (mx, my) = (self.monitor.x as f64, self.monitor.y as f64);
                if let Some(w) = &mut self.weird {
                    w.pointer(now, x - mx, y - my);
                }
            }
            if self.weird.as_ref().is_some_and(|w| w.ctx.swarm.as_ref().is_some_and(|s| s.seen()) && w.senses.idle(now) < 1.0) {
                // the cursor has just started to move: don't sleep out the slow round
                self.due.swarm = self.due.swarm.min(now + 1.0 / self.cfg.eye_fps);
            }
            if now >= self.due.swarm {
                self.swarm_tick(now)?;
            }
        }
        Ok(())
    }

    /// When the next job is due.
    fn next_wake(&self) -> f64 {
        let d = &self.due;
        let mut wake = d.lower.min(d.screen).min(d.info);
        if let Some(s) = self.extra.duration {
            wake = wake.min(self.t0 + s);
        }
        if self.paused {
            // the bus tells when that ends; only a helper has to be read meanwhile
            return if self.weird.is_some() { wake.min(d.data) } else { wake };
        }
        wake = wake.min(d.cover).min(d.data).min(d.eye).min(d.swarm).min(d.pointer);
        if self.weird.as_ref().is_some_and(|w| w.animated()) {
            wake = wake.min(d.scene);
        } else if self.dirty {
            wake = wake.min(d.frame);
        }
        wake
    }

    /// Runs until stopped, or until the X server goes away (then with an error).
    pub fn run(&mut self) -> Result<(), Error> {
        let (mut done, mut clicks, mut moved, mut real_at) = (Ok(()), 0, false, None);
        while !stopped() {
            let now = mono();
            if self.extra.duration.is_some_and(|s| now - self.t0 >= s) {
                break;
            }
            match catch_unwind(AssertUnwindSafe(|| self.tick(now))) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    done = Err(e);
                    break;
                }
                // whose fault it was cannot be told; the weird part is the likely one
                Err(_) if self.weird.is_some() => self.drop_weird(now),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
            match self.paint.flush().and_then(|()| self.paint.asked_to_close(&mut clicks, &mut moved)) {
                Ok(false) => {}
                Ok(true) => break,
                Err(e) => {
                    done = Err(e);
                    break;
                }
            }
            if std::mem::take(&mut moved) {
                self.due.cover = self.due.cover.min(self.looked + COVER_PACE);
            }
            if std::mem::take(&mut self.real_frame) {
                self.slowest = self.slowest.max(mono() - now);
                if let Some(t) = real_at {
                    self.gap = self.gap.max(now - t);
                }
                real_at = Some(now);
            } else if !self.lit || self.paused {
                real_at = None;
            }
            for _ in 0..std::mem::take(&mut clicks) {
                if let Err(e) = self.click() {
                    done = Err(e);
                }
            }
            if done.is_err() {
                break;
            }
            self.waker.wait(self.next_wake(), &[self.paint.fd(), self.saver.fd()]);
        }
        if let Some(w) = &mut self.weird {
            w.close();
        }
        done
    }
}

fn accented(cfg: &Config, info: Info) -> Info {
    Info { accent: cfg.accent.unwrap_or(info.accent), ..info }
}

/// Run fastfetch on a thread of its own; what it says comes through `to`.
fn collect(cfg: &Config, to: Sender<Info>) {
    let (binary, logo, structure) = (cfg.fastfetch.clone(), cfg.logo.clone(), cfg.structure.clone());
    std::thread::spawn(move || {
        let _ = to.send(sysinfo::collect(&binary, &logo, &structure));
        nudge();
    });
}
