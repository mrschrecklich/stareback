//! Memes and music (without sound).
use crate::eye::Pupil;
use crate::grid::{hex, len, Colour, Grid, Pos};

use super::draw::{self, hash};
use super::scene::*;

const MEME: Meta = Meta { pack: "memes", ..SCENE };
const SONG_WHISPER: Meta = Meta { pack: "music", ..WHISPER };

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Box::new(Sunglasses),
        Box::new(ThisIsFine::default()),
        Card::new(
            Meta {
                name: "over-9000",
                help: "at the 9001st keystroke of the day",
                pack: "memes",
                event: "over9000",
                level: 1,
                ..CARD
            },
            |ctx| draw::fit_big(&ctx.say("over 9000!"), ctx.cols - 4),
        )
        .colour(draw::ORANGE)
        .boxed(),
        Box::new(Wednesday::default()),
        Box::new(Clippy::default()),
        Box::new(DvdLogo),
        Box::new(Loss::default()),
        // music
        Box::new(WorkIt::new()),
        Box::new(Blue),
        Box::new(Tiger),
        Whisper::new(
            Meta { name: "april-30", help: "only on 30 April", weight: 20.0, ..SONG_WHISPER },
            &["tomorrow it's gonna be... you know."],
        )
        .ready(|ctx| (ctx.wall.date.month, ctx.wall.date.day) == (4, 30))
        .boxed(),
        Whisper::new(
            Meta { name: "october-1", help: "only on 1 October", weight: 20.0, ..SONG_WHISPER },
            &["September has ended. Time to wake somebody up."],
        )
        .ready(|ctx| (ctx.wall.date.month, ctx.wall.date.day) == (10, 1))
        .boxed(),
        PanelText::new(
            Meta { name: "acrostic", help: "read the first letters", pack: "music", length: 15.0, ..PANEL_TEXT },
            acrostic,
        )
        .boxed(),
        Whisper::new(Meta { name: "sandstorm", help: "which song is this?", ..SONG_WHISPER }, SONG_LINES).boxed(),
    ]
}

#[rustfmt::skip]
const SONG_LINES: &[&str] = &[
    "du du du du du",
    "yes, that song. you clicked on it yourself.",
    "somebody has left a cage. reports say they are fine.",
];

struct Sunglasses;

impl Scene for Sunglasses {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "sunglasses",
            smooth: true,
            help: "after a long load has finished: the eye has earned them",
            pack: "memes",
            kind: Kind::Message,
            event: "load_done",
            level: 1,
            length: 10.0,
            rest: 1800.0,
            hooks: FRAME,
            ..EYE_SCENE
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, g: Grid) -> Grid {
        let Some((r0, c0, h, w)) = ctx.eye_box else { return g };
        let rest = r0 as f64 + h as f64 * 0.34;
        // they slide down onto the eye, and at the end up again
        let y = if t < 8.5 { rest.min((r0 - 8) as f64 + t * 7.0) } else { rest - (t - 8.5) * 14.0 };
        let lens = ((w as f64 * 0.36) as i32).max(6);
        let x = c0 + w / 2 - lens - 2;
        let mut line = |row: f64, col: i32, text: &str, colour| draw::float(&mut ctx.loose, row, col as f64, &[text], colour);
        for i in 0..(h / 4).max(3) {
            let row = y + i as f64;
            for side in 0..2 {
                let a = x + side * (lens + 4) + i / 2;
                let n = (lens - i).max(0);
                let shine = if i == 1 || i == 2 { a + 2 + 2 * i..a + 4 + 2 * i } else { 0..0 };
                for c in a..a + n {
                    line(row, c, "█", hex(if shine.contains(&c) { "#e8e8ec" } else { "#14161c" }));
                }
            }
        }
        for c in x + lens..x + lens + 4 {
            line(y, c, "▀", hex("#2a2e38")); // the bridge
        }
        g
    }
}

#[derive(Default)]
struct ThisIsFine {
    text: String,
}

impl Scene for ThisIsFine {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "this-is-fine",
            help: "memory is nearly full. it is fine",
            event: "memory_full",
            level: 1,
            length: 12.0,
            rest: HOUR,
            hooks: FRAME,
            ..MEME
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.text = ctx.say("this is fine.");
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let f = draw::fade_edge(t, 12.0, 2.0);
        let (r0, c0, h, w) = ctx.content();
        let bottom = (ctx.rows - 1).min(r0 + h + 2);
        for c in c0..ctx.cols.min(c0 + w) {
            let tall = (2 + hash(c.div_euclid(3), (t * 4.0) as i32, 0, 2) % 5) as f64 * f;
            for k in 0..tall as i32 {
                let ch = ['^', '*', '\''][(c + k).rem_euclid(3) as usize];
                g.set((bottom - k, c), ch, draw::mix(draw::RED, draw::YELLOW, k as f64 / 6.0));
            }
        }
        let (r, c) = ctx.middle((len(&self.text) + 4, 3));
        draw::art_solid(&mut g, r, c, &draw::boxed(&[&self.text], ""), draw::WHITE);
        g
    }
}

#[derive(Default)]
struct Wednesday {
    text: String,
    at: Pos,
}

const FROG: [&str; 4] = ["    @..@    ", "   (----)   ", "  ( >__< )  ", "  ^^ ~~ ^^  "];

impl Scene for Wednesday {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "wednesday",
            help: "only on Wednesdays",
            level: 1,
            length: 10.0,
            weight: 6.0,
            hooks: FRAME,
            ..MEME
        }
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        ctx.wall.weekday() == 2
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.text = ctx.say("It is Wednesday, my dudes.");
        self.at = ctx.spot((len(&self.text), 6));
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        draw::art(&mut g, r, c + 7, &FROG, draw::mix(ctx.bg, hex("#7fb069"), draw::fade(t, 10.0)));
        // the seed is the one Python uses when it is given none
        draw::dissolve(&mut g, r + 5, c, &self.text, draw::WHITE, t - 1.0, 8.5, 0);
        g
    }
}

#[derive(Default)]
struct Clippy {
    says: Vec<String>,
    at: Pos,
}

const CLIP: [&str; 8] = [" __ ", "/  \\", "|  |", "@  @", "|| |", "|| |", "|\\_/", "\\__/"];

impl Scene for Clippy {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "clippy",
            help: "it looks like you are doing something",
            length: 10.0,
            hooks: FRAME,
            ..MEME
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let what = match ctx.app.as_str() {
            "browser" => "putting off work",
            "terminal" => "typing something dangerous",
            "editor" => "fixing a bug you made",
            _ => "ignoring me",
        };
        let text = ctx
            .say("It looks like you're {w}. Would you like help?")
            .replace("{w}", &ctx.say(what));
        let mut rows = draw::wrap(&text, 32);
        rows.push(String::new());
        rows.push(ctx.say("( ) Yes   ( ) Also yes"));
        self.says = draw::boxed(&rows, "");
        let (w, h) = draw::size(&self.says);
        self.at = ctx.spot((w + 6, h.max(8)));
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        let mut clip = CLIP;
        if t % 3.0 < 0.3 {
            clip[3] = "-  -";
        }
        draw::art(&mut g, r, c, &clip, draw::GREY);
        if t > 0.8 {
            draw::art_solid(&mut g, r, c + 6, &self.says, draw::YELLOW);
        }
        g
    }
}

struct DvdLogo;

const LOGO: [&str; 3] = ["█▀▄ █ █ █▀▄", "█▄▀ ▀▄▀ █▄▀", "  ▀▀▀▀▀▀▀  "];
const LOGO_COLOURS: [Colour; 5] = [draw::CYAN, draw::ORANGE, draw::GREEN, draw::YELLOW, hex("#ad7fa8")];

/// Where something is that has gone `p` cells to and fro between 0 and `m`.
fn bounce(p: f64, m: f64) -> f64 {
    let k = if m > 0.0 { p.rem_euclid(2.0 * m) } else { 0.0 };
    if k <= m {
        k
    } else {
        2.0 * m - k
    }
}

impl Scene for DvdLogo {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "dvd",
            smooth: true,
            help: "a logo bounces around and almost hits the corner",
            level: 1,
            length: 40.0,
            hooks: FRAME,
            ..MEME
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (mx, my) = ((ctx.cols - 11) as f64, (ctx.rows - 3) as f64);
        // aimed at the lower right corner at t=30, but one row early: it never arrives
        let (x, y) = (30.0 * 14.0 - mx, 30.0 * 5.0 - my);
        let (px, py) = (t * 14.0 - x, t * 5.0 - y - 1.0);
        let hits = if mx > 0.0 && my > 0.0 { (px / mx).floor() as i32 + (py / my).floor() as i32 } else { 0 };
        let colour = LOGO_COLOURS[hits.rem_euclid(5) as usize];
        draw::float_solid(&mut g, &mut ctx.loose, bounce(py, my), bounce(px, mx), &LOGO, colour);
        g
    }
}

#[derive(Default)]
struct Loss {
    at: Pos,
}

impl Scene for Loss {
    fn meta(&self) -> &Meta {
        &Meta { name: "loss", help: "four small panels", pack: "memes", level: 1, length: 7.0, ..PANEL_TEXT }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.at = ctx.spot((6, 3));
    }

    fn target(&mut self, _: &mut Ctx, mut g: Grid) -> Grid {
        // beside the content if there is room: it is meant to be noticed late
        draw::art(&mut g, self.at.0, self.at.1, &["│  ││", "", "││ │_"], draw::DIM);
        g
    }
}

// --- music ------------------------------------------------------------------------------------------

const WORDS: [(&str, Colour); 4] =
    [("HARDER", draw::CYAN), ("BETTER", draw::GREEN), ("FASTER", draw::YELLOW), ("STRONGER", draw::ORANGE)];

/// A whisper that finds the place, with the words drawn one by one.
struct WorkIt {
    whisper: Whisper,
    step: usize,
}

impl WorkIt {
    fn new() -> WorkIt {
        let meta = Meta {
            name: "robots",
            help: "four words, one for each step the CPU climbs",
            length: 12.0,
            weight: 2.0,
            ..SONG_WHISPER
        };
        let whisper = Whisper::new(meta, &[]).ready(|ctx| ctx.cpu > 25.0).text(|_| WORDS.map(|w| w.0).join(" "));
        WorkIt { whisper, step: 0 }
    }
}

impl Scene for WorkIt {
    fn meta(&self) -> &Meta {
        self.whisper.meta()
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        Scene::ready(&self.whisper, ctx)
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.whisper.start(ctx);
        self.step = 0;
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        self.step = self.step.max((ctx.cpu / 25.0) as usize).max((t / 2.5) as usize).min(3);
        let (r, mut c) = self.whisper.at;
        let f = draw::fade(t, self.meta().length);
        for (word, colour) in &WORDS[..=self.step] {
            draw::put(&mut g, r, c, word, draw::mix(ctx.bg, *colour, f));
            c += len(word) + 1;
        }
        g
    }
}

struct Blue;

fn blue(grid: Grid, t: f64) -> Grid {
    draw::tint(grid, draw::BLUE, 0.85 * draw::fade_edge(t, 14.0, 3.0))
}

impl Scene for Blue {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "blue",
            help: "everything it sees is just blue",
            pack: "music",
            kind: Kind::Message,
            length: 14.0,
            hooks: FRAME | EYE,
            ..EYE_SCENE
        }
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, grid: Grid) -> Grid {
        blue(grid, t)
    }

    fn eye(&mut self, _: &mut Ctx, t: f64, grid: Grid) -> Grid {
        blue(grid, t)
    }
}

struct Tiger;

impl Scene for Tiger {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "tiger",
            help: "a slit pupil, orange stripes, and a training montage",
            pack: "music",
            kind: Kind::Message,
            pupil: Pupil::Slit,
            length: 12.0,
            still: false,
            hooks: EYE,
            ..PUPIL
        }
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let f = draw::fade_edge(t, 12.0, 1.5);
        let (_, cx) = iris_centre(&grid, ctx);
        let mut g = recolour(grid, draw::ORANGE, f);
        g.for_each_mut(|(r, c), v| {
            let c = c as f64;
            if (c - cx).abs() > 9.0 && (c * 0.75 + r as f64 * 0.9).sin() > 0.55 {
                v.colour = draw::mix(v.colour, draw::ORANGE, f);
            }
        });
        g
    }
}

#[rustfmt::skip]
const ACROSTIC: [&str; 23] = [
    "Network: mostly up", "Entropy: rising", "Volume: imaginary", "Editor: the other one", "Room: too warm", "",
    "Graphics: yes", "Objective: unclear", "Noise: a fan", "Nice level: 19", "Applets: gone since 2017", "",
    "Gravity: 9.81", "Interrupts: you", "Vsync: sometimes", "Exit code: 0", "",
    "Yaks: shaved", "Orphans: adopted", "Uptime: loyal", "", "Users: 1", "Ping: pong",
];

fn acrostic(ctx: &mut Ctx) -> Vec<TextRow> {
    let row = |line: &&str| match line.split_once(": ") {
        Some((key, value)) => vec![(0, key.into(), ctx.accent), (len(key), format!(": {value}"), draw::WHITE)],
        None => vec![],
    };
    ACROSTIC.iter().take(ctx.panel.2.max(5) as usize).map(row).collect()
}
