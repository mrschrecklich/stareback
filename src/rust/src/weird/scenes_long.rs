//! Things that build up over days: achievements, the eye's age, a story of one letter a day.
use crate::grid::{len, round, Grid, Pos};

use super::draw;
use super::scene::*;
use super::senses::Event;

/// (key, words, when it is reached: from the context and the waiting events)
pub type Achievement = (&'static str, &'static str, fn(&Ctx, &[Event]) -> bool);

#[rustfmt::skip]
pub const ACHIEVEMENTS: &[Achievement] = &[
    ("circled", "Vertigo: circled the eye three times", |_, e| e.contains(&"circled")),
    ("corners", "Cartographer: visited all four corners", |_, e| e.contains(&"corners")),
    ("still", "Statue: did nothing for an hour", |c, e| e.contains(&"return") && c.away >= HOUR),
    ("night", "Night shift: here at 4 a.m.", |c, _| c.wall.hour == 4 && c.idle < 60.0),
    ("uptime", "Immortal: 30 days without a reboot", |c, _| c.uptime > 30.0 * DAY),
    ("fifty", "Regular: seen 50 scenes", |c, _| c.state.shown.len() >= 50),
    ("full", "Hoarder: filled the memory", |_, e| e.contains(&"memory_full")),
    // these need Watch: without it `usage` is None and nothing is counted
    ("keys", "Pianist: 20,000 keystrokes in a day", |c, _| c.usage.is_some() && c.state.today.keys >= 20000),
    ("marathon", "Marathon: 42 metres of mouse, times ten", |c, _| c.usage.is_some() && c.state.today.metres >= 420.0),
    ("browser", "Tabs, not spaces: four hours of browser in a day", |c, _| c.seconds_in("browser") >= 4.0 * HOUR),
];

const STORY: &str = "LOOKUPIAMSTILLHEREANDIWILLWAIT"; // 30 letters, one a day

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Box::new(Unlocked::default()),
        Box::new(Birthday::default()),
        Whisper::new(
            Meta {
                name: "neglected",
                help: "it was switched off for days, and remembers",
                event: "neglected",
                rest: HOUR,
                ..WHISPER
            },
            &[
                "You switched me off. I dreamt of nothing. It was dark and had no resolution.",
                "Days. It has been days. The logo did not even call.",
            ],
        )
        .boxed(),
        Whisper::new(
            Meta { name: "age", help: "how old the eye is, and how it feels about it", rest: 7.0 * DAY, ..WHISPER },
            &[],
        )
        .ready(|ctx| ctx.state.age_days(ctx.wall.date) >= 2)
        .text(|ctx| {
            let n = ctx.state.age_days(ctx.wall.date);
            let mood = match n {
                ..14 => "I am {n} days old. Everything is new.",
                14..90 => "I am {n} days old. I have seen things. Mostly the taskbar.",
                _ => "I am {n} days old. When I was young, windows had borders.",
            };
            ctx.say(mood).replace("{n}", &n.to_string())
        })
        .boxed(),
        Box::new(Letter::default()),
        Box::new(HaveWeMet::default()),
        Whisper::new(
            Meta {
                name: "corners",
                help: "visit all four corners of the screen",
                event: "corners",
                rest: HOUR,
                ..WHISPER
            },
            &["You found all four corners. There is a fifth. I won't say where."],
        )
        .boxed(),
    ]
}

/// Achievement in Python; that name is the table's here.
#[derive(Default)]
struct Unlocked {
    card: Vec<String>,
}

impl Scene for Unlocked {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "achievement",
            smooth: true,
            help: "a small achievement, shown once",
            event: "achievement",
            level: 1,
            length: 7.0,
            rest: 0.0,
            hooks: FRAME,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let any = "Curious: looked at every scene";
        let name = ctx.say(ctx.achievement.unwrap_or(any));
        self.card = draw::boxed(&[name], &ctx.say("Achievement unlocked"));
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (w, h) = draw::size(&self.card);
        let up = (t / 0.6).min((7.0 - t) / 0.6).clamp(0.0, 1.0);
        let r = ctx.rows as f64 - (h + 1) as f64 * up;
        draw::float_solid(&mut g, &mut ctx.loose, r, (ctx.cols - w - 3).max(0) as f64, &self.card, draw::YELLOW);
        g
    }
}

#[derive(Default)]
struct Birthday {
    text: String,
    at: Pos,
}

const CAKE: [&str; 6] = [
    "      i  i  i      ",
    "    __|__|__|__    ",
    "   {~~~~~~~~~~~}   ",
    " __{___________}__ ",
    "{~~~~~~~~~~~~~~~~~}",
    "{_________________}",
];

impl Scene for Birthday {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "birthday",
            help: "the eye's birthday: the day it first ran",
            event: "birthday",
            level: 1,
            length: 14.0,
            hooks: FRAME,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let years = round(ctx.state.age_days(ctx.wall.date) as f64 / 365.25).max(1);
        let text = "I am {n} today. You forgot. It's fine.";
        self.text = ctx.say(text).replace("{n}", &years.to_string());
        self.at = ctx.spot((len(&self.text).max(20), 8));
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        let f = draw::fade(t, 14.0);
        draw::art(&mut g, r, c, &CAKE, draw::mix(ctx.bg, draw::hex("#e6a8c8"), f));
        if t < 10.0 {
            for x in [6, 9, 12] {
                let flame = if (t * 3.0 + x as f64) as i32 % 2 != 0 { "*" } else { "'" };
                draw::put(&mut g, r, c + x, flame, draw::mix(ctx.bg, draw::YELLOW, f));
            }
        }
        draw::dissolve(&mut g, r + 7, c, &self.text, draw::WHITE, t - 1.0, 14.0 - 1.5, 0);
        g
    }
}

#[derive(Default)]
struct Letter {
    ch: &'static str,
    at: Pos,
}

impl Scene for Letter {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "letter-of-the-day",
            help: "one odd letter a day. together they say something",
            level: 1,
            length: 45.0,
            weight: 2.0,
            rest: 20.0 * HOUR,
            hooks: FRAME,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let i = (ctx.state.story.max(1) - 1) as usize % STORY.len();
        self.ch = &STORY[i..=i];
        self.at = ctx.spot((3, 1));
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let colour = draw::mix(ctx.bg, ctx.accent, 0.75 * draw::fade_edge(t, 45.0, 6.0));
        draw::put(&mut g, self.at.0, self.at.1, self.ch, colour);
        g
    }
}

#[derive(Default)]
struct HaveWeMet {
    text: String,
}

impl Scene for HaveWeMet {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "forgotten",
            help: "after \"Forget everything\"",
            event: "forgotten",
            level: 1,
            length: 9.0,
            rest: 0.0,
            hush: true,
            hooks: FRAME | EYE,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.text = ctx.say("Hello. Have we met?");
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let Some((r0, c0, h, w)) = ctx.eye_box.filter(|_| 0.6 < t && t < 3.0) else { return grid };
        let mut g = Grid::new(); // the lids close for a moment
        for c in c0 + 2..c0 + w - 2 {
            g.set((r0 + h / 2, c), '-', draw::DIM);
        }
        g
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r0, c0, h, w) = ctx.eye_or_content();
        let (r, c) = ((r0 + h + 2).min(ctx.rows - 1), (c0 + (w - len(&self.text)).div_euclid(2)).max(0));
        draw::dissolve(&mut g, r, c, &self.text, draw::WHITE, t - 3.2, 9.0 - 3.2, 0);
        g
    }
}
