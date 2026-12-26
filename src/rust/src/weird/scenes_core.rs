//! Whispers, comments on real facts, your own lines, and lines of the panel that lie.
use crate::grid::Grid;
use crate::livestats::format_uptime;

use super::draw;
use super::scene::*;

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Whisper::new(CREEPY, CREEPY_LINES).boxed(),
        Whisper::new(SARCASTIC, SARCASTIC_LINES).boxed(),
        Whisper::new(CHAOS, CHAOS_LINES).colour(draw::ORANGE).boxed(),
        Whisper::new(
            Meta {
                name: "own-line",
                help: "one of your own lines, from lines.txt beside the settings file",
                weight: 3.0,
                rest: 1800.0,
                ..WHISPER
            },
            &[],
        )
        .colour(draw::WHITE)
        .ready(|ctx| !ctx.own_lines.is_empty())
        .text(|ctx| {
            if ctx.own_lines.is_empty() {
                return "lines.txt".into();
            }
            let line = ctx.rng.choice(&ctx.own_lines).clone();
            ctx.say(&line)
        })
        .boxed(),
        Whisper::new(
            Meta {
                name: "late-hour",
                help: "remarks on the hour, between midnight and five",
                rest: 6.0 * HOUR,
                weight: 4.0,
                ..WHISPER
            },
            &[
                "Again.",
                "The others are asleep. I checked.",
                "Tomorrow has already started without you.",
                "One of us needs sleep, and I have no lids. Wait.",
            ],
        )
        .ready(|ctx| ctx.wall.hour < 5 && ctx.idle < 300.0)
        .prefix(|ctx| ctx.wall.strftime("%-H:%M. "))
        .boxed(),
        Whisper::new(
            Meta {
                name: "long-uptime",
                help: "remarks on how long the PC has been running",
                rest: 2.0 * DAY,
                ..WHISPER
            },
            &[
                "Awake for {t}. I can see sounds now.",
                "{t} without a reboot. We are becoming something else.",
            ],
        )
        .ready(|ctx| ctx.uptime > 4.0 * DAY)
        .fill(|ctx, text| text.replace("{t}", &format_uptime(ctx.uptime)))
        .boxed(),
        Whisper::new(
            Meta {
                name: "own-cost",
                help: "the wallpaper's real CPU use, and a threat",
                tones: &["sarcastic", "narrator", "creepy"],
                ..WHISPER
            },
            &["I use {n}% of one CPU core. I could use more."],
        )
        .fill(|ctx, text| {
            let n = format!("{:.1}", ctx.own_cpu.max(0.1));
            text.replace("{n}", &n)
        })
        .boxed(),
        Whisper::new(
            Meta {
                name: "back-sarcastic",
                help: "after a break: it counted the minutes",
                event: "return",
                tones: &["sarcastic", "narrator"],
                rest: 1800.0,
                ..WHISPER
            },
            &[
                "{n} minutes. I counted. I had nothing else to do.",
                "Oh, you're back. I just had the place to myself.",
            ],
        )
        .fill(|ctx, text| text.replace("{n}", &crate::grid::round(ctx.away / 60.0).max(1).to_string()))
        .boxed(),
        Whisper::new(
            Meta { name: "fourth-wall", help: "it knows it is a wallpaper", weight: 2.0, ..WHISPER },
            FOURTH_WALL_LINES,
        )
        .fill(|ctx, text| text.replace("{rows}", &ctx.rows.to_string()).replace("{cols}", &ctx.cols.to_string()))
        .boxed(),
        Lie::new(LYING_LINE, LIES).boxed(),
        Box::new(LyingPanel::default()),
    ]
}

const CREEPY: Meta = Meta {
    name: "whisper-creepy",
    help: "a quiet line that should not be there",
    tones: &["creepy"],
    weight: 3.0,
    rest: 3.0 * HOUR,
    ..WHISPER
};
#[rustfmt::skip]
const CREEPY_LINES: &[&str] = &[
    "did you hear that too?",
    "it is quieter when you are gone",
    "I was here before the wallpaper",
    "don't count the eyes",
    "one of us blinked",
    "you moved the mouse. or did it move you?",
    "there are more of us when you look away",
    "the cursor knows the way",
    "nothing is behind this window",
    "I keep the light on for you",
    "we were just talking about you",
    "almost",
];

const SARCASTIC: Meta = Meta {
    name: "whisper-sarcastic",
    help: "the eye has opinions",
    tones: &["sarcastic"],
    weight: 3.0,
    rest: 3.0 * HOUR,
    ..WHISPER
};
#[rustfmt::skip]
const SARCASTIC_LINES: &[&str] = &[
    "Take your time. I'm only a wallpaper.",
    "Great work. Whatever it is.",
    "I'd help, but I have no hands.",
    "Another window. That will fix it.",
    "You could also close something.",
    "I see everything. It's mostly scrolling.",
    "Your desktop icons asked me to say hello.",
    "I have one job, and I'm better at mine.",
    "Save the file. I won't say it twice.",
    "Somebody should tidy this up. Not me.",
];

const CHAOS: Meta = Meta {
    name: "whisper-chaos",
    help: "a loud line that makes no sense",
    tones: &["chaos"],
    level: 2,
    weight: 2.0,
    rest: 3.0 * HOUR,
    ..WHISPER
};
#[rustfmt::skip]
const CHAOS_LINES: &[&str] = &[
    "THE PIXELS ARE LOOSE",
    "WHO LET THE CURSOR OUT",
    "EVERYTHING IS FINE IN THE TOP LEFT CORNER",
    "ERROR: SUCCESS",
    "I HAVE REPLACED ONE LETTER. GOOD LUCK.",
    "THIS MESSAGE IS UPSIDE DOWN ON THE INSIDE",
    "NOBODY PANIC. SOMEBODY PANIC.",
];

#[rustfmt::skip]
const FOURTH_WALL_LINES: &[&str] = &[
    "You put windows in front of me. I have learned to see through them.",
    "I am {rows} rows and {cols} columns. That is all there is of me.",
    "Somewhere there is an off switch. We don't talk about it.",
    "This line was written by someone who will never meet you. Hello, {user}.",
    "If you can read this, the window is too small.",
    "I had a line for this moment, but it was cut.",
];

const LYING_LINE: Meta = Meta {
    name: "lying-line",
    help: "one line of the panel says something else for a few seconds",
    weight: 5.0,
    rest: 1800.0,
    ..LIE
};
#[rustfmt::skip]
const LIES: &[LieLine] = &[
    (&["Uptime"], "too long"),
    (&["Uptime"], "since before you were born"),
    (&["Memory"], "I remember everything"),
    (&["Memory"], "enough to know better"),
    (&["Swap"], "places with me?"),
    (&["Host"], "you"),
    (&["OS"], "none of your business x86_64"),
    (&["Kernel"], "popcorn 6.8"),
    (&["Packages"], "3 (lost in the post)"),
    (&["Shell"], "she sells them by the sea"),
    (&["Display"], "the one you are staring at"),
    (&["CPU"], "a very small man, thinking hard"),
    (&["GPU"], "she draws what I tell her"),
    (&["Disk"], "full of things you forgot"),
    (&["Locale"], "here"),
    (&["Local IP"], "behind you"),
    (&["Theme", "Icons", "Font", "Cursor"], "bold of you"),
    (&["DE", "WM", "WM Theme"], "held together by hope"),
    (&["Battery"], "running on spite"),
    (&["Resolution"], "to do better next year"),
];

/// Every line it can change is a lie at once.
#[derive(Default)]
struct LyingPanel {
    all: Vec<(i32, i32, String)>, // (row, column, text), one a row
}

impl Scene for LyingPanel {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "lying-panel",
            help: "every line it can change is a lie at once",
            level: 3,
            weight: 1.5,
            length: 9.0,
            ..LIE
        }
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        !lie_options(ctx, LIES).is_empty()
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let mut options = lie_options(ctx, LIES);
        ctx.rng.shuffle(&mut options);
        self.all.clear();
        for (row, col, words) in options {
            if self.all.iter().all(|l| l.0 != row) {
                self.all.push((row, col, ctx.say(words)));
            }
        }
    }

    fn target(&mut self, ctx: &mut Ctx, mut g: Grid) -> Grid {
        for (row, col, text) in &self.all {
            tell_lie(&mut g, ctx, *row, *col, text);
        }
        g
    }
}
