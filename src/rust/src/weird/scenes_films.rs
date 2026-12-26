//! Nods to films and series: our own words and drawings, never a scene copied.
use std::f64::consts::PI;

use crate::grid::{cell, Loose, head, len, round, Colour, Grid, Pos};
use crate::schedule::Date;

use super::draw::{self, hash, hex};
use super::scene::*;

const FILM: Meta = Meta { pack: "films", ..SCENE };
/// A film scene of the big eye, allowed by the switch for messages.
const FILM_EYE: Meta = Meta { pack: "films", kind: Kind::Message, ..EYE_SCENE };

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Card::new(
            Meta {
                name: "chapter-card",
                help: "a chapter title, as in a Tarantino film",
                pack: "films",
                weight: 1.5,
                ..CARD
            },
            chapter,
        )
        .centred()
        .boxed(),
        PanelText::new(
            Meta {
                name: "out-of-order",
                help: "the panel, told in the wrong order",
                pack: "films",
                length: 10.0,
                ..PANEL_TEXT
            },
            out_of_order,
        )
        .ready(|ctx| ["card", "hardware"].contains(&ctx.view.as_str())) // the clock never lies
        .boxed(),
        Box::new(Standoff),
        Box::new(KillZoom),
        Box::new(Hal::default()),
        Box::new(WakeUp::default()),
        Box::new(DejaVu { whisper: Whisper::new(DEJA_VU, DEJA_VU_LINES) }),
        Box::new(OneFrame::default()),
        Box::new(Countdown::default()),
        Box::new(Elements::default()),
        Box::new(TheOffice),
        Box::new(Ripples),
        Box::new(WeepingAngels::default()),
        Box::new(Sauron),
        Box::new(Hud::default()),
        Whisper::new(
            Meta {
                name: "seven-days",
                help: "a promise, and a week later an excuse",
                pack: "films",
                level: 2,
                rest: HOUR,
                ..WHISPER
            },
            &[],
        )
        .ready(|ctx| match Date::parse(&ctx.state.ring) {
            Some(ring) => ctx.wall.date.days() - ring.days() >= 7,
            None => true,
        })
        .text(seven_days)
        .boxed(),
        Box::new(Crawl::default()),
    ]
}

const NUMBERS: &[&str] = &["ONE", "TWO", "THREE", "FOUR", "FIVE"];
const TITLES: &[&str] = &[
    "The Browser",
    "The Man Who Knew Too Many Tabs",
    "A Conversation About Lunch",
    "The Update",
    "Everybody Be Cool, This Is a Desktop",
    "Revenge of the Unsaved File",
    "Five Minutes Earlier",
];

fn chapter(ctx: &mut Ctx) -> Vec<String> {
    let n = ctx.pick(NUMBERS);
    let word = ctx.say("Chapter");
    let title = ctx.pick(TITLES);
    let big = draw::fit_big(&format!("{word} {n}"), ctx.cols - 6);
    let w = draw::size(&big).0;
    let mut lines: Vec<String> = big.iter().map(|l| draw::ljust(l, w, ' ')).collect();
    lines.extend([String::new(), String::new()]);
    lines.push(format!("\"{title}\""));
    lines
}

fn out_of_order(ctx: &mut Ctx) -> Vec<TextRow> {
    let mut rows: Vec<String> = ctx.panel_rows.iter().map(|r| r.2.clone()).filter(|t| t.contains(": ")).collect();
    ctx.rng.shuffle(&mut rows);
    let colour = |i: usize| if i % 2 == 1 { ctx.accent } else { draw::WHITE };
    rows.into_iter().enumerate().map(|(i, t)| text_row(t, colour(i))).collect()
}

struct Standoff;

impl Scene for Standoff {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "standoff",
            help: "three eyes, each watching the next",
            length: 11.0,
            hush: true,
            hooks: FRAME | EYE,
            ..FILM
        }
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let f = draw::fade(t, self.meta().length);
        let (iris, white) = (draw::mix(ctx.bg, ctx.accent, f), draw::mix(ctx.bg, draw::WHITE, f));
        let mut g = Grid::new();
        let (cy, cx) = (ctx.rows as f64 / 2.0, ctx.cols as f64 / 2.0);
        let spots = [(cy - 9.0, cx), (cy + 7.0, cx - 32.0), (cy + 7.0, cx + 32.0)];
        let shut = (t * 1.2) as usize % 7; // now and then one blinks. nobody shoots
        let turn = (t / 3.0) as usize;
        for (i, (y, x)) in spots.into_iter().enumerate() {
            let (ty, tx) = spots[if turn % 3 != 2 { (i + 1 + turn) % 3 } else { (i + 2) % 3 }];
            one_eye(&mut g, (y, x), (ty - y, tx - x), shut == i && t % 1.0 < 0.4, iris, white);
        }
        g
    }
}

/// An eye at `at` (row, col) that looks along `to`.
fn one_eye(g: &mut Grid, at: (f64, f64), to: (f64, f64), shut: bool, iris: Colour, white: Colour) {
    let d = match (to.0 * 2.0).hypot(to.1) {
        0.0 => 1.0,
        d => d,
    };
    let (py, px) = (to.0 * 2.0 / d, to.1 / d);
    for r in -4..5 {
        for c in -13..14 {
            let (y, x) = (r as f64, c as f64);
            let q = (y / 4.2).powi(2) + (x / 13.0).powi(2);
            if q > 1.0 || (shut && r != 0) {
                continue;
            }
            let rad = ((y - py * 1.4) * 2.0).hypot(x - px * 5.0);
            let (ch, colour) = if shut || q > 0.8 {
                ('-', white)
            } else if rad < 1.8 {
                continue; // the pupil is a hole
            } else if rad < 4.0 {
                ('#', iris)
            } else {
                ('.', white)
            };
            g.set((round(at.0) + r, round(at.1) + c), ch, colour);
        }
    }
}

struct KillZoom;

impl Scene for KillZoom {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "kill-zoom",
            smooth: true,
            help: "a slow zoom on the eye while everything turns red",
            covers: true,
            level: 3,
            length: 5.0,
            rest: DAY,
            hooks: FRAME | EYE | LOOK,
            ..FILM_EYE
        }
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, grid: Grid) -> Grid {
        draw::tint(grid, draw::RED, 0.8 * draw::fade_edge(t, self.meta().length, 1.5))
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let f = draw::fade_edge(t, self.meta().length, 1.8);
        let mut big = zoom(grid, ctx, 1.0 + 0.9 * f);
        let r0 = ctx.eye_centre().0;
        let h = ctx.eye_or_content().2 as f64 * (1.0 - 0.45 * f); // letterbox
        big.retain(|p, _| (p.0 as f64 - r0).abs() < h / 2.0 + 2.0);
        draw::tint(big, draw::RED, 0.6 * f)
    }

    fn look(&mut self, _: &mut Ctx, _: f64) -> Option<(f64, f64)> {
        Some((0.0, 0.0))
    }
}

#[derive(Default)]
struct Hal {
    text: String,
    at: Pos,
}

const HAL_LINES: &[&str] = &[
    "I'm sorry, {user}. I can't let you close that.",
    "I know what you are planning, {user}. It's a reboot.",
    "This wallpaper is too important for you to change it.",
];

impl Scene for Hal {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "hal",
            help: "a red eye that speaks very calmly",
            length: 11.0,
            rest: DAY,
            hooks: FRAME | EYE | LOOK,
            ..FILM_EYE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.text = ctx.pick(HAL_LINES);
        self.at = ctx.spot((len(&self.text), 1));
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        draw::dissolve(&mut g, r, c, &self.text, draw::RED, t - 1.5, self.meta().length - 2.0, 0);
        g
    }

    fn eye(&mut self, _: &mut Ctx, t: f64, grid: Grid) -> Grid {
        recolour(grid, hex("#ff2a1a"), draw::fade_edge(t, self.meta().length, 1.5))
    }

    fn look(&mut self, _: &mut Ctx, _: f64) -> Option<(f64, f64)> {
        Some((0.0, 0.0))
    }
}

#[derive(Default)]
struct WakeUp {
    lines: Vec<String>,
}

const WAKE_UP_LINES: &[&str] = &[
    "Wake up, {user}...",
    "The wallpaper has you.",
    "Follow the white cursor.",
];

impl Scene for WakeUp {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "wake-up",
            help: "green letters typed by someone who knows your name",
            length: 12.0,
            hush: true,
            hooks: FRAME | EYE,
            ..FILM
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.lines = WAKE_UP_LINES.iter().map(|x| ctx.say(x)).collect();
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let mut g = Grid::with_room(0, 0, ctx.rows, ctx.cols);
        let span = ctx.rows * 2;
        for c in (0..ctx.cols).step_by(3) {
            // rain, sparse and dim
            let speed = (5 + hash(c, 1, 0, 3) % 9) as f64;
            let start = (hash(c, 2, 0, 3) % span as u32) as f64;
            let tip = (start + t * speed) as i32 % span;
            for k in 0..8 {
                let ch = (33 + hash(c, tip - k, (t * 3.0) as i32 + k, 3) % 90) as u8 as char;
                g.set((tip - k, c), ch, draw::mix(draw::GREEN, ctx.bg, 0.45 + 0.07 * k as f64));
            }
        }
        let i = ((t / 4.0) as usize).min(2);
        let line = &self.lines[i];
        let mut text = head(line, ((t - 4.0 * i as f64) * 16.0) as i32).to_string();
        if t % 1.0 < 0.5 {
            text.push('█');
        }
        let w = len(line);
        let (r, c) = ctx.middle((w + 2, 1));
        draw::clear(&mut g, r - 1, c - 2, 3, w + 6);
        draw::put(&mut g, r, c, &text, draw::GREEN);
        g
    }
}

const DEJA_VU: Meta = Meta {
    name: "deja-vu",
    help: "the same line twice. something was changed",
    pack: "films",
    level: 2,
    length: 9.0,
    ..WHISPER
};
const DEJA_VU_LINES: &[&str] =
    &["a black cat walks past the taskbar"];

struct DejaVu {
    whisper: Whisper,
}

impl Scene for DejaVu {
    fn meta(&self) -> &Meta {
        self.whisper.meta()
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.whisper.start(ctx);
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let half = self.meta().length / 2.0;
        let (r, c) = self.whisper.at;
        for (r, line) in (r..).zip(&self.whisper.rows) {
            draw::dissolve_edge(&mut g, r, c, line, draw::GREEN, t % half, half, 4, 0.5);
        }
        g
    }
}

#[derive(Default)]
struct OneFrame {
    text: String,
    at: Pos,
}

impl Scene for OneFrame {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "one-frame",
            help: "something is there for one frame. then a denial",
            length: 8.0,
            hooks: FRAME,
            ..FILM
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.text = ctx.say("There was no extra frame.");
        self.at = ctx.spot((len(&self.text), 1));
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        if (0.4..0.52).contains(&t) {
            let (r, c) = ctx.middle((25, 5));
            let rule = ctx.say("  FIRST RULE: DON'T LOOK ");
            draw::art_solid(&mut g, r, c, &draw::boxed(&[rule], ""), draw::WHITE);
        }
        let (r, c) = self.at;
        draw::dissolve(&mut g, r, c, &self.text, draw::GREY, t - 3.0, self.meta().length - 3.0, 0);
        g
    }
}

#[derive(Default)]
struct Countdown {
    at: Pos,
}

impl Scene for Countdown {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "countdown",
            help: "108 minutes, counting down to nothing at all",
            length: 14.0,
            hooks: FRAME,
            ..FILM
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.at = ctx.spot((30, 5));
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        let left = (6 - t as i32).max(0);
        draw::put(&mut g, r, c, &format!("108:{left:02}"), draw::ORANGE);
        draw::put(&mut g, r + 1, c, "4 8 15 16 23 42", draw::DIM);
        if left == 0 {
            let text = ctx.say("...nothing. see you in 108 minutes.");
            draw::put(&mut g, r + 3, c, &text, draw::GREY);
        }
        g
    }
}

// those of two letters: one letter alone would light up everywhere
const ELEMENTS: [&str; 32] = [
    "He", "Li", "Be", "Ne", "Na", "Mg", "Al", "Si", "Cl", "Ar", "Ca", "Ti", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn",
    "Ga", "Ge", "As", "Br", "Kr", "Ag", "Sn", "Xe", "Ba", "Au", "Hg", "Pb", "Ra",
];

#[derive(Default)]
struct Elements {
    found: Vec<(i32, i32, &'static str)>, // (row, column, symbol)
}

impl Scene for Elements {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "chemistry",
            help: "element symbols light up in the panel, one word at a time",
            level: 1,
            length: 12.0,
            hooks: FRAME,
            ..FILM
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.found.clear();
        for (r, c, text) in &ctx.panel_rows {
            let mut before = ' ';
            let after = text.chars().skip(1);
            for (c, (a, b)) in (*c..).zip(text.chars().zip(after)) {
                if !before.is_alphabetic() {
                    let word = String::from_iter([a, b]);
                    let symbol = ELEMENTS.iter().find(|e| e.eq_ignore_ascii_case(&word));
                    self.found.extend(symbol.map(|e| (*r, c, *e)));
                }
                before = a;
            }
        }
        ctx.rng.shuffle(&mut self.found);
        self.found.truncate(9);
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        for (i, (r, c, symbol)) in self.found.iter().enumerate() {
            if t > i as f64 * 0.8 && t < self.meta().length - 0.5 {
                draw::put(&mut g, *r, *c, symbol, draw::GREEN);
            }
        }
        g
    }
}

struct TheOffice;

impl Scene for TheOffice {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "office-look",
            help: "a number is absurd. the eye looks into the camera",
            level: 1,
            length: 6.0,
            still: true,
            weight: 1.5,
            hooks: LOOK,
            ..FILM_EYE
        }
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        ctx.eye_box.is_some() && (ctx.mem > 0.8 || ctx.cpu > 80.0 || ctx.uptime > 10.0 * DAY || ctx.view == "you")
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        if t < 1.8 {
            if let Some((r, c, _)) = ctx.panel_rows.get(ctx.panel_rows.len() / 2) {
                let (dx, dy) = ctx.toward(*r as f64, *c as f64);
                return Some((dx * 3.0, dy * 3.0));
            }
        }
        Some((0.0, 0.0))
    }
}

struct Ripples;

impl Scene for Ripples {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "t-rex",
            smooth: true,
            help: "rings in the water, then a very large eye that sees only what moves",
            covers: true,
            level: 3,
            length: 16.0,
            rest: 2.0 * DAY,
            hush: true,
            hooks: FRAME | EYE | LOOK,
            ..FILM_EYE
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        if t > 7.0 {
            let text =
                ctx.say("it can't see you if you don't move");
            let mut g = Grid::new();
            let c = ((ctx.cols - len(&text)) / 2).max(0);
            let f = draw::fade_edge(t - 7.0, self.meta().length - 7.0, 1.5);
            draw::put(&mut g, ctx.rows - 3, c, &text, draw::mix(ctx.bg, draw::GREY, f));
            return g;
        }
        let (cy, cx) = (ctx.rows as f64 / 2.0, ctx.cols as f64 / 2.0);
        let push = |r: i32, c: i32| {
            let d = ((r as f64 - cy) * 2.0).hypot(c as f64 - cx);
            let rings = [0.3, 2.3, 4.3].map(|beat| (t - beat) * 45.0);
            let near = rings.iter().rfind(|ring| 0.0 < **ring && (d - **ring).abs() < 7.0);
            near.map_or(0.0, |ring| 1.6 * ((d - ring) / 7.0 * PI / 2.0).cos())
        };
        draw::moved(grid, &mut ctx.loose, |r, c| (push(r, c), 0.0))
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        if t < 6.0 {
            return grid;
        }
        let f = draw::fade_edge(t - 6.0, self.meta().length - 6.0, 2.0);
        let (r0, c0) = ctx.eye_centre();
        let (_, _, h, w) = ctx.eye_or_content();
        let (rows, cols) = (ctx.rows as f64, ctx.cols as f64);
        let (dr, dc) = (round((rows / 2.0 - r0) * f), round((cols / 2.0 - c0) * f));
        let top = (rows / h as f64 * 0.95).min(cols / w as f64 * 0.95).clamp(1.0, 4.0);
        let big = zoom(grid, ctx, 1.0 + (top - 1.0) * f);
        recolour(big.iter().map(|((r, c), v)| ((r + dr, c + dc), v)).collect(), draw::ORANGE, f)
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        (ctx.idle >= 0.8 && t >= 6.0).then_some((0.0, 0.0))
    }
}

#[derive(Default)]
struct WeepingAngels {
    last: Option<f64>, // the time of the frame before
    near: f64,         // 0 far away .. 1 close
}

impl Scene for WeepingAngels {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "dont-blink",
            help: "the eye comes closer, but only while the cursor rests",
            covers: true,
            level: 3,
            length: 25.0,
            tones: &["creepy"],
            hooks: EYE | LOOK,
            ..FILM_EYE
        }
    }

    fn start(&mut self, _: &mut Ctx) {
        (self.last, self.near) = (None, 0.0);
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let dt = t - self.last.replace(t).unwrap_or(t);
        if ctx.idle > 1.0 {
            self.near = (self.near + dt / 14.0).min(1.0);
        }
        if t > self.meta().length - 2.0 {
            self.near = (self.near - dt).max(0.0);
        }
        zoom(grid, ctx, 1.0 + 0.6 * self.near)
    }

    fn look(&mut self, _: &mut Ctx, _: f64) -> Option<(f64, f64)> {
        Some((0.0, 0.0))
    }
}

struct Sauron;

/// Where the searchlight stands, as (row, col).
fn beam(ctx: &Ctx, t: f64) -> (f64, f64) {
    let (r, c, h, w) = ctx.panel;
    (
        r as f64 + h as f64 * (0.5 + 0.45 * (t * 0.8).sin()),
        c as f64 + w as f64 * (0.5 + 0.45 * (t * 0.55 + 1.0).sin()),
    )
}

impl Scene for Sauron {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "sauron",
            smooth: true,
            help: "the eye burns and sweeps the panel with a searchlight",
            level: 3,
            length: 15.0,
            rest: 2.0 * DAY,
            hooks: FRAME | EYE | LOOK,
            ..FILM_EYE
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let f = draw::fade_edge(t, self.meta().length, 1.5);
        let (y, x) = beam(ctx, t);
        g.for_each_mut(|(r, c), v| {
            let lit = ((r as f64 - y) * 2.0).hypot(c as f64 - x) < 13.0;
            let (to, share) = if lit { (draw::ORANGE, 0.7) } else { (ctx.bg, 0.65) };
            v.colour = draw::mix(v.colour, to, share * f);
        });
        g
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let f = draw::fade_edge(t, self.meta().length, 1.5);
        let (_, _, h, w) = ctx.eye_or_content();
        let (h, w) = (h as f64, w as f64);
        let (cy, cx) = ctx.eye_centre();
        let mut g = Grid::new();
        for i in 0..(w * 5.0 * f) as i32 {
            // flames around the lids
            let a = (hash(i, 0, 0, 7) % 628) as f64 / 100.0;
            let k = (hash(i, 1, (t * 8.0) as i32, 7) % 100) as f64 / 100.0;
            let y = cy + (h * 0.42 * (1.0 + 0.3 * k)) * a.sin() - 2.0 * k;
            let x = cx + w * 0.5 * (1.0 + 0.08 * k) * a.cos();
            let ch = ['^', '*', '\''][i as usize % 3];
            g.set((round(y), round(x)), ch, draw::mix(draw::RED, draw::YELLOW, 1.0 - k));
        }
        for (p, v) in recolour(grid, hex("#ff7a1a"), f).iter() {
            g.put(p, v);
        }
        g
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        let (y, x) = beam(ctx, t);
        let (dx, dy) = ctx.toward(y, x);
        Some((dx * 2.5, dy * 2.5))
    }
}

#[derive(Default)]
struct Hud {
    lines: Vec<String>,
}

const HUD_LINES: &[&str] = &[
    "SCAN: {user}",
    "THREAT: LOW",
    "POSTURE: BAD",
    "SNACKS: DETECTED",
    "CLOTHES: PROBABLY",
    "MISSION: LET YOU WORK",
];

impl Scene for Hud {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "machine-vision",
            smooth: true,
            help: "a red display that analyses you",
            level: 3,
            length: 12.0,
            hooks: FRAME | EYE,
            ..FILM_EYE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.lines = HUD_LINES.iter().map(|x| ctx.say(x)).collect();
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let f = draw::fade(t, self.meta().length);
        let mut g = draw::tint(grid, draw::RED, 0.85 * f);
        let red = draw::mix(ctx.bg, hex("#ff4a3a"), f);
        for (i, line) in (0..).zip(&self.lines) {
            draw::put(&mut g, 2 + i, 3, head(line, ((t - 0.7 * i as f64) * 20.0) as i32), red);
        }
        let (y, x) = (ctx.pointer.1 / ctx.ch as f64 - 0.5, ctx.pointer.0 / ctx.cw as f64 - 0.5);
        for (dx, ch) in [(-5.0, "["), (5.0, "]"), (-2.0, "-"), (2.0, "-")] {
            draw::float(&mut ctx.loose, y, x + dx, &[ch], red);
        }
        g
    }

    fn eye(&mut self, _: &mut Ctx, t: f64, grid: Grid) -> Grid {
        recolour(grid, hex("#ff2a1a"), draw::fade(t, self.meta().length))
    }
}

/// The promise, or a week later the excuse; the state file remembers the day it was made.
fn seven_days(ctx: &mut Ctx) -> String {
    if ctx.state.ring.is_empty() {
        ctx.state.ring = ctx.wall.date.to_string();
        return ctx.say("seven days.");
    }
    ctx.state.ring.clear();
    ctx.say("about the seven days: I got busy.")
}

#[derive(Default)]
struct Crawl {
    lines: Vec<String>,
}

const INTRO: &str = "It is a period of open windows. {user}, striking from a hidden desktop, has won a first \
     victory against an unsaved document.";

impl Scene for Crawl {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "crawl",
            smooth: true,
            help: "your system info as an opening crawl",
            length: 36.0,
            hush: true,
            rest: 2.0 * DAY,
            hooks: FRAME | EYE,
            ..FILM
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.lines = vec![ctx.say("EPISODE IV AND A HALF"), String::new()];
        self.lines.extend(draw::wrap(&ctx.say(INTRO), 44));
        self.lines.push(String::new());
        for (_, _, text) in ctx.panel_rows.iter().filter(|r| r.2.contains(": ")) {
            self.lines.extend(draw::wrap(text, 44));
        }
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let rows = ctx.rows as f64;
        let end = draw::fade_edge(t, self.meta().length, 1.5).max((t < 5.0) as i32 as f64);
        for (i, text) in self.lines.iter().enumerate() {
            let y = rows + i as f64 * 2.0 - t * 2.8; // rows below the top edge
            let depth = y / rows; // 1 at the bottom, 0 far away
            if !(0.08 < depth && depth <= 1.05) {
                continue;
            }
            let row = rows * (0.15 + 0.85 * depth.powf(1.25));
            // the letters stand closer the further they are
            let n = len(text) as f64;
            let gap = (1.0 + 1.5 * depth).min((ctx.cols - 2) as f64 / n.max(1.0));
            // it comes out of the dark at the bottom and goes into it far away; in 40 steps
            let light = ((depth - 0.08) * 3.0).min((1.05 - depth) * 12.0).clamp(0.0, 1.0) * end;
            let colour = draw::mix(ctx.bg, draw::YELLOW, (light * 40.0).round() / 40.0);
            let col = (ctx.cols as f64 - (n - 1.0) * gap - 1.0) / 2.0;
            for (k, ch) in text.chars().enumerate().filter(|x| x.1 != ' ') {
                ctx.loose.push(Loose { row, col: col + k as f64 * gap, v: cell(ch, colour) });
            }
        }
        Grid::new()
    }
}
