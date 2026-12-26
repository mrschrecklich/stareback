//! Comments on what you do. The ones about programs need Watch; the titles need Watch = full.
use crate::grid::{len, Grid, Pos};

use super::draw;
use super::facts::{distance, number};
use super::scene::*;

const WATCHING: Meta = Meta { tones: &["creepy", "sarcastic", "chaos"], ..WHISPER };

/// A remark that needs Watch; a `ready` of its own must ask for `usage` too.
fn watching(meta: Meta, lines: &'static [&'static str]) -> Whisper {
    Whisper::new(meta, lines).ready(|ctx| ctx.usage.is_some())
}

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        watching(
            Meta {
                name: "app-comment",
                help: "a remark about the program you switched to",
                event: "app",
                rest: 900.0,
                ..WATCHING
            },
            &[],
        )
        .text(|ctx| {
            let other: &[&'static str] = &["What is that one for?"];
            ctx.pick(COMMENTS.iter().find(|c| c.0 == ctx.app).map_or(other, |c| c.1))
        })
        .boxed(),
        watching(
            Meta {
                name: "title-comment",
                help: "a remark about the website or file in front",
                level: 2,
                rest: 1200.0,
                weight: 3.0,
                ..WATCHING
            },
            &[],
        )
        .ready(|ctx| ctx.usage.as_ref().is_some_and(|u| !u.site.is_empty() || !u.file.is_empty()))
        .text(|ctx| {
            let (site, file) = ctx.usage.as_ref().map_or(Default::default(), |u| (u.site.clone(), u.file.clone()));
            if !file.is_empty() {
                return ctx.pick(FILES).replace("{x}", &file);
            }
            ctx.pick(SITES).replace("{x}", if site.is_empty() { "..." } else { &site })
        })
        .boxed(),
        watching(
            Meta {
                name: "switching",
                help: "many switches between programs in two minutes",
                rest: HOUR,
                weight: 5.0,
                ..WATCHING
            },
            &["{n} switches in 2 minutes. Looking for something?"],
        )
        .ready(|ctx| ctx.usage.as_ref().is_some_and(|u| u.switched.len() >= 10))
        .fill(|ctx, text| text.replace("{n}", &ctx.usage.as_ref().map_or(11, |u| u.switched.len()).to_string()))
        .boxed(),
        watching(
            Meta {
                name: "slow-typing",
                help: "late, and your typing slows down",
                rest: 6.0 * HOUR,
                weight: 4.0,
                ..WATCHING
            },
            &["Keystrokes per minute are falling. So are your eyelids."],
        )
        .ready(|ctx| {
            let Some(u) = &ctx.usage else { return false };
            let rate = u.keys_per_minute(ctx.now, 120.0);
            let late = ctx.wall.hour >= 23 || ctx.wall.hour < 5;
            late && 0.0 < rate && rate < 0.6 * u.keys_per_minute(ctx.now, 600.0)
        })
        .boxed(),
        watching(
            Meta {
                name: "daily-total",
                help: "one of today's numbers, with an opinion",
                rest: 3.0 * HOUR,
                weight: 2.0,
                ..WATCHING
            },
            DAILY,
        )
        .fill(|ctx, text| {
            let t = &ctx.state.today;
            text.replace("{k}", &number(t.keys))
                .replace("{m}", &distance(t.metres))
                .replace("{c}", &number(t.clicks))
        })
        .boxed(),
        Box::new(TenThousand::default()),
        Whisper::new(
            Meta {
                name: "invented-fact",
                help: "a made-up number about you. nothing was counted",
                weight: 2.0,
                rest: 3.0 * HOUR,
                ..WHISPER
            },
            UNWATCHED,
        )
        .ready(|ctx| ctx.facts.mode != "true")
        .boxed(),
    ]
}

/// (kind of program, remarks)
#[rustfmt::skip]
const COMMENTS: &[(&str, &[&str])] = &[
    ("browser", &["Back to the browser. We both knew.",
                  "One more tab. For balance."]),
    ("files", &["It's not in that folder either.",
                "Have you tried 'Downloads'? It's always 'Downloads'."]),
    ("terminal", &["Ah. Someone who types.", "sudo make me a sandwich. No?"]),
    ("editor", &["I'd have named that variable differently.",
                 "It compiles in my head."]),
    ("music", &["Louder. I can't hear it, but louder."]),
    ("video", &["I can only see the back of it."]),
    ("chat", &["Tell them I said hello."]),
    ("mail", &["You have mail. You always have mail."]),
    ("games", &["Work, then."]),
    ("settings", &["Are you here to change me?"]),
    ("office", &["Row 12 is wrong. I won't say how I know."]),
    ("ai", &["You two seem close."]),
];

#[rustfmt::skip]
const FILES: &[&str] = &[
    "{x}. A brave name for a file.",
    "I have read {x}. I have questions.",
];

#[rustfmt::skip]
const SITES: &[&str] = &[
    "{x} again? I'll pretend I didn't see it.",
    "{x}. For research, of course.",
];

#[rustfmt::skip]
const DAILY: &[&str] = &[
    "{k} keystrokes today. I read none of them. I could have.",
    "Your mouse has travelled {m} today. It is no closer to home.",
    "{c} clicks. Did any of them help?",
];

#[rustfmt::skip]
const UNWATCHED: &[&str] = &[
    "You blinked 11 times since the last message. I blinked 12.",
    "73 % of your clicks were unnecessary. I made that up. Or did I?",
    "Today you sighed 17 times. One of them was me.",
    "The mouse has asked me to tell you it needs a day off.",
];

#[derive(Default)]
struct TenThousand {
    text: String,
    at: Pos,
}

impl Scene for TenThousand {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "ten-thousand",
            help: "the 10,000th keystroke of the day: every eye blinks at once",
            event: "keys10000",
            level: 1,
            length: 6.0,
            hooks: FRAME,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        if let Some(swarm) = &mut ctx.swarm {
            swarm.synchrony(ctx.now);
        }
        self.text = ctx.say("Keystroke number 10,000. A small ceremony.");
        self.at = ctx.spot((len(&self.text), 1));
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        draw::dissolve(&mut g, self.at.0, self.at.1, &self.text, draw::YELLOW, t, 6.0, 0);
        g
    }
}
