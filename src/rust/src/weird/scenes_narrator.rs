//! The narrator: a voice that tells the story of someone sitting at a PC.
use crate::grid::{round, Grid};

use super::draw;
use super::scene::*;

const TONES: &[&str] = &["narrator"];
const NARRATION: Meta = Meta { tones: TONES, length: 10.0, rest: HOUR, ..WHISPER };

fn narration(meta: Meta, lines: &'static [&'static str]) -> Whisper {
    Whisper::new(meta, lines).colour(draw::YELLOW)
}

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        narration(
            Meta { name: "narrator", help: "a voice describes what you do", weight: 5.0, rest: 1800.0, ..NARRATION },
            NARRATES,
        )
        .boxed(),
        narration(
            Meta {
                name: "narrator-app",
                help: "the voice comments on the program you switch to",
                event: "app",
                rest: 900.0,
                ..NARRATION
            },
            &[],
        )
        .text(|ctx| {
            let other = "{user} opened something. The narrator had not prepared for this.";
            ctx.say(APPS.iter().find(|a| a.0 == ctx.app).map_or(other, |a| a.1))
        })
        .boxed(),
        narration(
            Meta { name: "narrator-sulks", help: "nobody moves, so the voice narrates the CPU", ..NARRATION },
            &["Fine. I'll narrate the CPU. The CPU was at {n} percent. It was content. Unlike some."],
        )
        .ready(|ctx| ctx.idle > 180.0)
        .fill(|ctx, text| text.replace("{n}", &format!("{:.0}", ctx.cpu)))
        .boxed(),
        Box::new(TheLine::default()),
        PanelText::new(
            Meta {
                name: "the-end-is-never",
                help: "at midnight",
                event: "midnight",
                level: 1,
                length: 20.0,
                rest: HOUR,
                ..PANEL_TEXT
            },
            |ctx| {
                let phrase = ctx.say("the end is never ");
                let (w, h) = (ctx.panel.3.max(20) as usize, ctx.panel.2.max(8) as usize);
                let text = phrase.repeat(w * h / phrase.len() + 2); // one byte a letter
                let colour = |i| if i % 2 != 0 { draw::YELLOW } else { draw::GREY };
                (0..h).map(|i| text_row(&text[i * w..(i + 1) * w], colour(i))).collect()
            },
        )
        .boxed(),
    ]
}

#[rustfmt::skip]
const NARRATES: &[&str] = &[
    "This is the story of a person named {user}. {user} looked at a screen.",
    "{user} moved the mouse to the left. This was wrong, but {user} did not know that yet.",
    "When {user} came to a set of two open windows, {user} chose the one on the left.",
    "{user} believed that all of this had been {user}'s own idea.",
    "And then something exciting happened. No. Wait. That was next week.",
    "Nobody was watching. {user} found that reassuring. It was also not true.",
];

/// (kind of program, words)
#[rustfmt::skip]
const APPS: &[(&str, &str)] = &[
    ("browser", "{user} opened the browser. This was not in the script."),
    ("terminal", "{user} opened a terminal, to look busy."),
    ("files", "{user} searched for the file. The file did not wish to be found."),
    ("editor", "{user} began to write. We shall not speak of what came out."),
    ("settings", "{user} opened the settings, as if anything could be changed."),
];

#[derive(Default)]
struct TheLine {
    say: Vec<String>,
}

const THE_LINE: [&str; 3] = [
    "Follow the line. The line knows the way.",
    "...the line may be lost.",
    "The line would like to apologise.",
];

/// (row, column) of the line's `k`-th piece.
fn path(ctx: &Ctx, k: i32) -> (f64, f64) {
    let (k, cols) = (k as f64, ctx.cols as f64);
    let base = ctx.rows as f64 * 0.12 + 1.0;
    if k > cols * 0.55 {
        // here it loses its nerve
        let u = (k - cols * 0.55) / 9.0;
        return (base + 3.0 * u.sin() + 2.0 * (u * 2.3).sin(), cols * 0.55 + 16.0 * (u * 0.8).sin());
    }
    (base, k)
}

impl Scene for TheLine {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "the-line",
            smooth: true,
            help: "follow the line. it knows where it is going. probably",
            tones: TONES,
            level: 2,
            length: 18.0,
            hooks: FRAME,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.say = THE_LINE.iter().map(|x| ctx.say(x)).collect();
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let f = draw::fade_edge(t, 18.0, 1.0);
        let colour = draw::mix(ctx.bg, draw::YELLOW, f);
        for k in 0..(t * ctx.cols as f64 / 9.0) as i32 {
            let (r, c) = path(ctx, k);
            draw::float(&mut ctx.loose, r, c, &["━"], colour);
        }
        let text = &self.say[if t < 6.0 { 0 } else if t < 12.0 { 1 } else { 2 }];
        draw::put(&mut g, round(ctx.rows as f64 * 0.12) + 8, 4, text, draw::mix(ctx.bg, draw::WHITE, f));
        g
    }
}
