//! What a scene is, and the context they draw from. The scenes_*.rs beside this file are the examples for writing one.
//!
//! A scene has a trigger (an event, a condition, or just chance), a pack, a lowest weirdness
//! level, a length and a rest period: its `Meta`. It changes what is drawn in up to four ways,
//! and names the ones it uses in `Meta::hooks`, so the renderer only redraws what can change.
use crate::cover::{cells_show, Rect};
use crate::eye::{Pupil, GLINT, GREYS, LID};
use crate::grid::{head, len, Colour, Grid, Loose, Pos};
use crate::rng::Rng;
use crate::schedule::Wall;

use super::draw;
use super::facts::Facts;
use super::state::State;
use super::swarm::Swarm;
use super::usage::Usage;

/// (row, col, height, width).
pub type Area = (i32, i32, i32, i32);

/// The switch in the settings that allows a scene.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Message,
    Glitch,
    Mood,
    Real, // the eye turns real: a switch and a rhythm of its own
}

// what `Meta::hooks` is made of
pub const TARGET: u8 = 1;
pub const FRAME: u8 = 2;
pub const EYE: u8 = 4;
pub const LOOK: u8 = 8;

pub const HOUR: f64 = 3600.0;
pub const DAY: f64 = 86400.0;

#[derive(Clone, Copy, Debug)]
pub struct Meta {
    pub name: &'static str,
    pub help: &'static str,
    pub pack: &'static str, // one of PACKS for a reference, else ""
    pub kind: Kind,
    pub level: i32, // the lowest weirdness level (1 subtle .. 4 unhinged)
    pub length: f64,
    pub smooth: bool, // something in it moves: 60 frames a second instead of 20
    pub tones: &'static [&'static str], // only in these tones ("mixed" allows every scene); []: in all
    pub event: &'static str,            // started by this event; "": by chance
    pub weight: f64,
    pub rest: f64,       // seconds before it may be shown again
    pub hush: bool,      // the swarm shuts its eyes meanwhile
    pub covers: bool,    // its eye grows over the panel: text behind it is hidden
    pub still: bool,     // nothing in it moves by itself: only the morph animates
    pub needs_eye: bool, // only when the big eye is on the screen
    pub no_eye: bool,    // the big eye is gone meanwhile, and is not computed
    pub pupil: Pupil,    // the eye's pupil meanwhile
    pub hooks: u8,       // which of TARGET, FRAME, EYE and LOOK it uses
}

impl Meta {
    /// Frames a second.
    pub fn fps(&self) -> f64 {
        if self.smooth { 60.0 } else { 20.0 }
    }
}

// Where a scene starts from: `Meta { name: "x", help: "...", ..SCENE }`.
pub const SCENE: Meta = Meta {
    name: "",
    help: "",
    pack: "",
    kind: Kind::Message,
    level: 2,
    length: 7.0,
    smooth: false,
    tones: &[],
    event: "",
    weight: 1.0,
    rest: DAY,
    hush: false,
    covers: false,
    still: false,
    needs_eye: false,
    no_eye: false,
    pupil: Pupil::Round,
    hooks: 0,
};
pub const WHISPER: Meta = Meta { level: 1, length: 8.0, hooks: FRAME, ..SCENE };
pub const PANEL_TEXT: Meta = Meta { still: true, length: 9.0, hooks: TARGET, ..SCENE };
pub const CARD: Meta = Meta { length: 5.0, hush: true, no_eye: true, hooks: FRAME | EYE, ..SCENE };
pub const LIE: Meta = Meta { still: true, level: 1, length: 8.0, hooks: TARGET, ..SCENE };
/// For scenes of the big eye (EyeScene in Python).
pub const EYE_SCENE: Meta = Meta { kind: Kind::Mood, rest: 7200.0, needs_eye: true, ..SCENE };

/// For scenes that only give it another pupil (Pupil in Python).
pub const PUPIL: Meta = Meta { length: 25.0, still: true, ..EYE_SCENE };

/// A scene. What it chose when it started it keeps in its own fields (`ctx.store` in Python);
/// they are still there from the last time when `start` is called, so `start` sets all of them.
pub trait Scene {
    fn meta(&self) -> &Meta;

    fn ready(&self, ctx: &Ctx) -> bool {
        !self.meta().needs_eye || ctx.eye_box.is_some()
    }

    /// Choose the words and places.
    fn start(&mut self, _ctx: &mut Ctx) {}

    /// Other text in the panel. The wallpaper's morph scrambles into it and back.
    fn target(&mut self, _ctx: &mut Ctx, grid: Grid) -> Grid {
        grid
    }

    /// Changes the finished cells of a frame. `t` is seconds into the scene.
    fn frame(&mut self, _ctx: &mut Ctx, _t: f64, grid: Grid) -> Grid {
        grid
    }

    /// Changes the big eye's cells.
    fn eye(&mut self, _ctx: &mut Ctx, _t: f64, grid: Grid) -> Grid {
        if self.meta().no_eye { Grid::new() } else { grid }
    }

    /// Where the big eye looks, as pixels (x, y) from its centre; None: at the cursor.
    fn look(&mut self, _ctx: &mut Ctx, _t: f64) -> Option<(f64, f64)> {
        None
    }

    /// It turns the eye real, this way.
    fn real(&self) -> Option<crate::real::turn::Way> {
        None
    }
}

/// Everything a scene may look at. The engine fills it in before each call.
pub struct Ctx {
    pub cols: i32,
    pub rows: i32,
    pub cw: i32,
    pub ch: i32,
    pub accent: Colour,
    pub bg: Colour,
    pub user: String,
    pub host: String,
    pub level: i32,
    pub tone: &'static str,
    pub look: (&'static str, &'static str), // the real eye's colour and light, as set
    pub wall: Wall,
    pub now: f64,
    pub uptime: f64,
    pub cpu: f64,
    pub mem: f64,     // fraction used
    pub own_cpu: f64, // this program's own share of one core, percent
    pub eye_box: Option<Area>,
    pub panel: Area,
    pub panel_rows: Vec<(i32, i32, String)>, // the panel's rows as (row, col, text)
    pub pointer: (f64, f64),                 // pixels, relative to the monitor
    pub idle: f64,                           // seconds since the last sign of life
    pub away: f64,                           // how long the break lasted that just ended
    pub app: String,                         // the program in front, a known kind or ""
    pub app_name: String,
    pub facts: Facts,
    pub usage: Option<Usage>, // None with Watch off
    pub achievement: Option<&'static str>,
    pub scenes_shown: i32,
    pub runtime: f64, // seconds since the wallpaper started
    pub view: String,
    pub state: State,
    pub own_lines: Vec<String>,
    pub loose: Vec<Loose>, // characters between the cells; `frame` and `eye` add theirs
    pub rng: Rng,
    pub swarm: Option<Swarm>,
    pub solid: Vec<Rect>, // what windows cover of the wallpaper, in its pixels
}

impl Ctx {
    /// Whether anything of these cells can be seen beside the windows.
    pub fn shows(&self, area: Area) -> bool {
        let cell = (self.cw, self.ch);
        cells_show(area, cell, (self.cols * cell.0, self.rows * cell.1), &self.solid)
    }

    /// The text with the names in it.
    pub fn say(&self, text: &str) -> String {
        text.replace("{user}", &self.user).replace("{host}", &self.host)
    }

    pub fn pick(&mut self, options: &[&'static str]) -> String {
        let text = *self.rng.choice(options);
        self.say(text)
    }

    /// Seconds today per kind of program ("browser", ...); 0 with Watch off.
    pub fn seconds_in(&self, kind: &str) -> f64 {
        self.usage.as_ref().map_or(0.0, |u| u.seconds_in(&self.state, kind))
    }

    // -- places ---------------------------------------------------------------------------------

    /// (row, col, height, width) of the eye and the panel together.
    pub fn content(&self) -> Area {
        let (r, c, h, w) = self.panel;
        let Some((er, ec, eh, ew)) = self.eye_box else { return self.panel };
        let (r1, c1) = ((r + h).max(er + eh), (c + w).max(ec + ew));
        let (r, c) = (r.min(er), c.min(ec));
        (r, c, r1 - r, c1 - c)
    }

    /// The big eye's box, or the content's if there is no eye.
    pub fn eye_or_content(&self) -> Area {
        self.eye_box.unwrap_or_else(|| self.content())
    }

    /// A random free place (row, col) for a block of (width, height) beside the content; the
    /// middle of the screen when there is none. Takes what `draw::size` gives.
    pub fn spot(&mut self, (w, h): (i32, i32)) -> Pos {
        let (r, c, ch, cw) = self.content();
        let (rows, cols) = (self.rows, self.cols);
        let mut places = Vec::new();
        if r > h + 1 {
            places.push((1, 2, r - 1 - h, cols - w - 2));
        }
        if rows - (r + ch) > h + 1 {
            places.push((r + ch + 1, 2, rows - h - 1, cols - w - 2));
        }
        if c - 2 >= w + 2 {
            places.push((1, 2, rows - h - 1, c - 2 - w));
        }
        if cols - (c + cw) - 2 >= w + 2 {
            places.push((1, c + cw + 2, rows - h - 1, cols - w - 2));
        }
        places.retain(|p| p.2 >= p.0 && p.3 >= p.1);
        if places.is_empty() {
            return self.middle((w, h));
        }
        let (r0, c0, r1, c1) = *self.rng.choice(&places);
        (self.rng.randint(r0, r1), self.rng.randint(c0, c1))
    }

    /// Where a block of (width, height) stands in the middle of the screen.
    pub fn middle(&self, (w, h): (i32, i32)) -> Pos {
        ((self.rows - h).div_euclid(2).max(0), (self.cols - w).div_euclid(2).max(0))
    }

    /// (row, col) of the big eye's centre, or of the content's if there is no eye.
    pub fn eye_centre(&self) -> (f64, f64) {
        let (r, c, h, w) = self.eye_or_content();
        (r as f64 + h as f64 / 2.0, c as f64 + w as f64 / 2.0)
    }

    /// What `look` returns to make the eye look at a cell.
    pub fn toward(&self, row: f64, col: f64) -> (f64, f64) {
        let (r, c) = self.eye_centre();
        ((col - c) * self.cw as f64, (row - r) * self.ch as f64)
    }
}

// --- building blocks most jokes share ------------------------------------------------------------

type Ready = fn(&Ctx) -> bool;
type Look = fn(&Ctx, f64) -> Option<(f64, f64)>;

fn is_ready(ready: Option<Ready>, meta: &Meta, ctx: &Ctx) -> bool {
    (!meta.needs_eye || ctx.eye_box.is_some()) && ready.is_none_or(|f| f(ctx))
}

/// A short line that appears beside the content and dissolves again.
pub struct Whisper {
    meta: Meta,
    lines: &'static [&'static str],
    colour: Colour,
    ready: Option<Ready>,
    text: Option<fn(&mut Ctx) -> String>,
    prefix: Option<fn(&Ctx) -> String>,
    fill: Option<fn(&Ctx, String) -> String>,
    // chosen by `start`
    pub rows: Vec<String>,
    pub at: Pos,
    pub seed: i32,
}

impl Whisper {
    /// Shows one of `lines`.
    pub fn new(meta: Meta, lines: &'static [&'static str]) -> Whisper {
        Whisper {
            meta,
            lines,
            colour: draw::GREY,
            ready: None,
            text: None,
            prefix: None,
            fill: None,
            rows: vec![],
            at: (0, 0),
            seed: 0,
        }
    }

    pub fn colour(self, colour: Colour) -> Whisper {
        Whisper { colour, ..self }
    }

    pub fn ready(self, ready: Ready) -> Whisper {
        Whisper { ready: Some(ready), ..self }
    }

    /// Words of its own, instead of one of `lines`.
    pub fn text(self, text: fn(&mut Ctx) -> String) -> Whisper {
        Whisper { text: Some(text), ..self }
    }

    /// Fills the gaps ("{n}") of the line that was picked.
    pub fn fill(self, fill: fn(&Ctx, String) -> String) -> Whisper {
        Whisper { fill: Some(fill), ..self }
    }

    /// Something to say before the line.
    pub fn prefix(self, prefix: fn(&Ctx) -> String) -> Whisper {
        Whisper { prefix: Some(prefix), ..self }
    }

    pub fn boxed(self) -> Box<dyn Scene> {
        Box::new(self)
    }
}

impl Scene for Whisper {
    fn meta(&self) -> &Meta {
        &self.meta
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        is_ready(self.ready, &self.meta, ctx)
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let mut text = match self.text {
            Some(text) => text(ctx),
            None => ctx.pick(self.lines),
        };
        if let Some(fill) = self.fill {
            text = fill(ctx, text);
        }
        if let Some(prefix) = self.prefix {
            text.insert_str(0, &prefix(ctx));
        }
        self.rows = draw::wrap(&text, (ctx.cols - 6).clamp(12, 56));
        self.at = ctx.spot(draw::size(&self.rows));
        self.seed = ctx.rng.randrange(1 << 16);
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        let (w, h) = draw::size(&self.rows);
        if self.at == ctx.middle((w, h)) {
            draw::clear(&mut g, r - 1, c - 2, h + 2, w + 4);
        }
        for (r, line) in (r..).zip(&self.rows) {
            draw::dissolve(&mut g, r, c, line, self.colour, t, self.meta.length, self.seed);
        }
        g
    }
}

/// A row of a `PanelText`: (columns from the panel's left edge, text, colour) pieces.
pub type TextRow = Vec<(i32, String, Colour)>;

/// A `TextRow` of one text in one colour.
pub fn text_row(text: impl Into<String>, colour: Colour) -> TextRow {
    vec![(0, text.into(), colour)]
}

/// Replaces the panel's text for a while; the wallpaper's own morph does the animation.
pub struct PanelText {
    meta: Meta,
    rows: fn(&mut Ctx) -> Vec<TextRow>,
    ready: Option<Ready>,
    look: Option<Look>,
    pub panel: Vec<TextRow>, // chosen by `start`
}

impl PanelText {
    pub fn new(meta: Meta, rows: fn(&mut Ctx) -> Vec<TextRow>) -> PanelText {
        PanelText { meta, rows, ready: None, look: None, panel: vec![] }
    }

    pub fn ready(self, ready: Ready) -> PanelText {
        PanelText { ready: Some(ready), ..self }
    }

    pub fn look(mut self, look: Look) -> PanelText {
        self.meta.hooks |= LOOK;
        PanelText { look: Some(look), ..self }
    }

    pub fn boxed(self) -> Box<dyn Scene> {
        Box::new(self)
    }
}

impl Scene for PanelText {
    fn meta(&self) -> &Meta {
        &self.meta
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        is_ready(self.ready, &self.meta, ctx)
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.panel = (self.rows)(ctx);
    }

    fn target(&mut self, ctx: &mut Ctx, mut g: Grid) -> Grid {
        let (r, c, h, w) = ctx.panel;
        draw::clear(&mut g, r, c, h, w);
        let r = r + (h - self.panel.len() as i32).max(0) / 2;
        for (r, row) in (r..).zip(&self.panel) {
            for (dx, text, colour) in row {
                draw::put(&mut g, r, c + dx, head(text, ctx.cols - c - dx), *colour);
            }
        }
        g
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        self.look.and_then(|f| f(ctx, t))
    }
}

/// Lines in the middle of a cleared screen, like a title card.
pub struct Card {
    meta: Meta,
    card: fn(&mut Ctx) -> Vec<String>,
    colour: Colour,
    ready: Option<Ready>,
    centred: bool,
    pub lines: Vec<String>, // chosen by `start`
}

impl Card {
    pub fn new(meta: Meta, card: fn(&mut Ctx) -> Vec<String>) -> Card {
        Card { meta, card, colour: draw::YELLOW, ready: None, centred: false, lines: vec![] }
    }

    pub fn colour(self, colour: Colour) -> Card {
        Card { colour, ..self }
    }

    pub fn ready(self, ready: Ready) -> Card {
        Card { ready: Some(ready), ..self }
    }

    /// Every line in the middle for itself, not the block as a whole.
    pub fn centred(self) -> Card {
        Card { centred: true, ..self }
    }

    pub fn boxed(self) -> Box<dyn Scene> {
        Box::new(self)
    }
}

impl Scene for Card {
    fn meta(&self) -> &Meta {
        &self.meta
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        is_ready(self.ready, &self.meta, ctx)
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.lines = (self.card)(ctx);
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let (w, h) = draw::size(&self.lines);
        let (r, c) = ctx.middle((w, h));
        let colour = draw::mix(ctx.bg, self.colour, draw::fade(t, self.meta.length));
        let mut g = Grid::new();
        for (r, line) in (r..).zip(&self.lines) {
            let c = if self.centred { c + (w - len(line)) / 2 } else { c };
            draw::put(&mut g, r, c, line, colour);
        }
        g
    }
}

/// The keys of the panel's lines it may stand behind, and the words.
pub type LieLine = (&'static [&'static str], &'static str);

/// The places in the panel the lies fit: (row, column of the value, words). A row with block
/// digits or a time in it has no key, so the clock is never touched.
pub fn lie_options(ctx: &Ctx, lies: &[LieLine]) -> Vec<(i32, i32, &'static str)> {
    let mut out = Vec::new();
    for (row, col, text) in &ctx.panel_rows {
        let Some((key, _)) = text.split_once(": ") else { continue };
        let name = key.split(" (").next().unwrap_or(key);
        for (keys, words) in lies {
            if keys.contains(&name) {
                out.push((*row, col + len(key) + 2, *words));
            }
        }
    }
    out
}

/// Write `text` over the value that starts at (row, col), in the value's colour.
pub fn tell_lie(g: &mut Grid, ctx: &Ctx, row: i32, col: i32, text: &str) {
    let colour = g.iter().find(|(p, _)| p.0 == row && p.1 >= col).map_or(draw::WHITE, |(_, v)| v.colour);
    g.retain(|p, _| p.0 != row || p.1 < col);
    draw::put(g, row, col, head(text, ctx.cols - col), colour);
}

/// One line of the panel says something else for a few seconds.
pub struct Lie {
    meta: Meta,
    lies: &'static [LieLine],
    lie: Option<(i32, i32, String)>, // chosen by `start`
}

impl Lie {
    pub fn new(meta: Meta, lies: &'static [LieLine]) -> Lie {
        Lie { meta, lies, lie: None }
    }

    pub fn boxed(self) -> Box<dyn Scene> {
        Box::new(self)
    }
}

impl Scene for Lie {
    fn meta(&self) -> &Meta {
        &self.meta
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        !lie_options(ctx, self.lies).is_empty()
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let options = lie_options(ctx, self.lies);
        self.lie = None;
        if !options.is_empty() {
            let (row, col, words) = *ctx.rng.choice(&options);
            self.lie = Some((row, col, ctx.say(words)));
        }
    }

    fn target(&mut self, ctx: &mut Ctx, mut g: Grid) -> Grid {
        if let Some((row, col, text)) = &self.lie {
            tell_lie(&mut g, ctx, *row, *col, text);
        }
        g
    }
}

// --- the big eye's cells ---------------------------------------------------------------------------

fn in_iris(colour: Colour) -> bool {
    colour != GLINT && colour != LID && !GREYS.contains(&colour)
}

/// The cells of the eye's coloured ring.
pub fn iris(g: &Grid) -> Vec<Pos> {
    g.iter().filter(|(_, v)| in_iris(v.colour)).map(|(p, _)| p).collect()
}

/// (row, col) of the middle of the ring; the eye's own middle while it is shut.
pub fn iris_centre(g: &Grid, ctx: &Ctx) -> (f64, f64) {
    let cells = iris(g);
    if cells.len() < 4 {
        return ctx.eye_centre();
    }
    let (r, c) = cells.iter().fold((0, 0), |sum, p| (sum.0 + p.0, sum.1 + p.1));
    (r as f64 / cells.len() as f64, c as f64 / cells.len() as f64)
}

/// The ring in another colour, fully so at f=1.
pub fn recolour(mut g: Grid, colour: Colour, f: f64) -> Grid {
    g.for_each_mut(|_, v| {
        if in_iris(v.colour) {
            v.colour = draw::mix(v.colour, colour, f * 0.85);
        }
    });
    g
}

/// The eye `f` times as large around its own centre.
pub fn zoom(g: Grid, ctx: &Ctx, f: f64) -> Grid {
    if f <= 1.01 || g.is_empty() {
        return g;
    }
    let (r0, c0) = ctx.eye_centre();
    let (top, left, bottom, right) = draw::bounds(&g);
    let to = |centre: f64, v: i32| (centre + (v as f64 - centre) * f) as i32; // cut, as Python's int()
    let from = |centre: f64, v: i32| (centre + (v as f64 + 0.5 - centre) / f).floor() as i32;
    let mut out = Grid::with_room(0, 0, ctx.rows, ctx.cols);
    for r in to(r0, top).max(0)..=to(r0, bottom).min(ctx.rows - 1) {
        for c in to(c0, left).max(0)..=to(c0, right).min(ctx.cols - 1) {
            if let Some(v) = g.get((from(r0, r), from(c0, c))) {
                out.put((r, c), v);
            }
        }
    }
    out
}
