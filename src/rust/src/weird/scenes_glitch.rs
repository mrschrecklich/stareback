//! Glitches: small ones for a second, and the loud ones. None changes brightness over a large
//! area more than three times a second (tests/scenes.rs measures every scene).
use crate::grid::{head, round, Grid, Pos};
use crate::morph::glyph;

use super::draw::{self, hash};
use super::scene::*;

const GLITCH: Meta = Meta { kind: Kind::Glitch, rest: 1200.0, ..SCENE };

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Box::new(TornRows),
        Box::new(ColourShift),
        Box::new(WrongCharacter::default()),
        Box::new(Static),
        Box::new(Leak),
        Box::new(Melt),
        Box::new(WhereWereYou),
        Box::new(Panic),
        Box::new(Wave),
    ]
}

struct TornRows;

impl Scene for TornRows {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "torn-rows",
            help: "a few rows slip sideways",
            level: 1,
            length: 1.4,
            weight: 3.0,
            hooks: FRAME,
            ..GLITCH
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let k = (t * 6.0) as i32;
        let (r0, _, h, _) = ctx.content();
        let torn: Vec<(i32, i32)> = (0..2 + ctx.level)
            .map(|i| (r0 + (hash(i, k / 2, 1, 5) % h.max(1) as u32) as i32, (hash(i, k, 2, 5) % 13) as i32 - 6))
            .collect();
        let shift = |r: i32| torn.iter().rfind(|s| s.0 == r).map_or(0, |s| s.1);
        grid.iter().map(|((r, c), v)| ((r, c + shift(r)), v)).collect()
    }
}

struct ColourShift;

impl Scene for ColourShift {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "colour-shift",
            help: "the colours come apart for a moment",
            level: 1,
            length: 1.6,
            weight: 2.0,
            hooks: FRAME,
            ..GLITCH
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let f = draw::fade_edge(t, 1.6, 0.5) * 0.7;
        let ghost = draw::mix(ctx.bg, draw::CYAN, 0.5 * f);
        let mut g: Grid = grid.iter().map(|((r, c), v)| ((r, c + 1), crate::grid::cell(v.ch, ghost))).collect();
        for ((r, c), v) in grid.iter() {
            let to = if (r + (t * 5.0) as i32) % 3 != 0 { draw::RED } else { draw::CYAN };
            g.set((r, c), v.ch, draw::mix(v.colour, to, f));
        }
        g
    }
}

#[derive(Default)]
struct WrongCharacter {
    wrong: Option<(Pos, char)>,
}

impl Scene for WrongCharacter {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "wrong-character",
            help: "one letter is wrong. it stays wrong for a minute",
            level: 1,
            length: 60.0,
            still: true,
            weight: 3.0,
            hooks: TARGET,
            ..GLITCH
        }
    }

    fn start(&mut self, _: &mut Ctx) {
        self.wrong = None;
    }

    fn target(&mut self, ctx: &mut Ctx, mut g: Grid) -> Grid {
        // letters of the panel only: a digit might belong to the clock, and the clock never lies
        let c0 = ctx.panel.1;
        if self.wrong.is_none() {
            let cells: Vec<Pos> = g.iter().filter(|(p, v)| v.ch.is_alphabetic() && p.1 >= c0).map(|(p, _)| p).collect();
            if !cells.is_empty() {
                let odd = ['ʞ', 'ɐ', 'ǝ', 'ɥ', '¿', 'ß', 'ø', 'Ʒ'];
                self.wrong = Some((*ctx.rng.choice(&cells), *ctx.rng.choice(&odd)));
            }
        }
        if let Some((at, ch)) = self.wrong {
            if let Some(v) = g.get(at) {
                g.set(at, ch, v.colour);
            }
        }
        g
    }
}

struct Static;

impl Scene for Static {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "static",
            smooth: true,
            help: "the panel dissolves into noise from one side to the other",
            level: 2,
            length: 2.4,
            hooks: FRAME,
            ..GLITCH
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (_, c0, _, w) = ctx.content();
        let x = c0 as f64 - 12.0 + (w + 24) as f64 * t / 2.4;
        let k = (t * 10.0) as i32;
        g.for_each_mut(|(r, c), v| {
            if (c as f64 - x).abs() < 10.0 {
                (v.ch, v.colour) = (glyph(hash(r, c, k, 3)), draw::mix(v.colour, draw::GREEN, 0.5));
            }
        });
        g
    }
}

struct Leak;

impl Scene for Leak {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "eye-leak",
            smooth: true,
            help: "the eye's cells spill into the panel",
            level: 2,
            length: 6.0,
            hooks: EYE,
            ..GLITCH
        }
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let Some((_, _, _, w)) = ctx.eye_box else { return grid };
        let reach = draw::fade_edge(t, 6.0, 2.5);
        let spill = |r: i32, c: i32| {
            let h = (hash(r, c, 0, 4) % 100) as f64;
            if h < 26.0 * reach {
                round((w as f64 * 0.5 + h * 1.5) * reach)
            } else {
                0
            }
        };
        grid.iter().map(|((r, c), v)| ((r, c + spill(r, c)), v)).collect()
    }
}

/// How far the cell at (r, c) has fallen.
fn fall(t: f64, c: i32) -> f64 {
    let start = (hash(0, c.div_euclid(2), 0, 6) % 100) as f64 / 60.0;
    let s = (t.min(5.0) - start).max(0.0);
    let drop = 1.4 * s * s * (0.6 + (hash(0, c, 1, 6) % 100) as f64 / 130.0);
    if t > 5.5 {
        return drop * (1.0 - (t - 5.5) / 2.5).max(0.0).powi(2); // and back up
    }
    drop
}

fn melted(ctx: &mut Ctx, t: f64, grid: Grid, share: f64) -> Grid {
    let rows = ctx.rows;
    draw::moved(grid, &mut ctx.loose, |r, c| ((fall(t, c) * share).min((rows - 1 - r).max(0) as f64), 0.0))
}

struct Melt;

const MELT: Meta = Meta {
    name: "melt",
    smooth: true,
    help: "the text runs down the screen and pulls itself together",
    level: 3,
    length: 9.0,
    rest: DAY,
    hooks: FRAME | EYE,
    ..GLITCH
};

impl Scene for Melt {
    fn meta(&self) -> &Meta {
        &MELT
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        melted(ctx, t, grid, 1.0)
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        melted(ctx, t, grid, 0.7)
    }
}

struct WhereWereYou;

impl Scene for WhereWereYou {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "back-chaos",
            smooth: true,
            help: "after a break: everything melts and asks a question",
            event: "return",
            tones: &["chaos"],
            rest: 7200.0,
            ..MELT
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let mut g = melted(ctx, t, grid, 1.0);
        if 3.0 < t && t < 7.5 {
            let rows = draw::fit_big(&ctx.say("where were you"), ctx.cols - 4);
            let (w, h) = draw::size(&rows);
            let (r, c) = ctx.middle((w, h));
            draw::clear(&mut g, r - 1, c - 2, h + 2, w + 4);
            let f = draw::fade_edge(t - 3.0, 4.5, 0.6);
            draw::art(&mut g, r, c, &rows, draw::mix(ctx.bg, draw::ORANGE, f));
        }
        g
    }

    fn eye(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        if 3.0 < t && t < 7.5 {
            return Grid::new();
        }
        melted(ctx, t, grid, 0.7)
    }
}

struct Panic;

const PANIC: [&str; 14] = [
    "[    0.000000] wallpaper: tried to look away, could not",
    "[    0.000214] BUG: unable to handle eye contact at 0000000000000000",
    "[    0.000391] Oops: 0002 [#1] LOOK NOLOCK",
    "[    0.000512] CPU: 3 PID: 1 Comm: eye Tainted: G        W  (creepy)",
    "[    0.000733] RIP: 0010:stare_back+0x2a/0x40",
    "[    0.000901] Call Trace:",
    "[    0.000902]  <TASK>",
    "[    0.000917]  blink+0x0/0x10",
    "[    0.000931]  blink+0x0/0x10",
    "[    0.000944]  do_not_blink+0x66/0x666",
    "[    0.000958]  entry_POINT_OF_NO_RETURN+0x5/0x7",
    "[    0.000971]  </TASK>",
    "[    0.001207] Kernel panic - not syncing: Attempted to kill the mood!",
    "[    0.001208] ---[ end Kernel panic - not syncing ]---",
];

impl Scene for Panic {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "kernel-panic",
            help: "a fake crash that ends by itself",
            level: 4,
            tones: &["chaos"],
            length: 11.0,
            rest: 3.0 * DAY,
            hush: true,
            hooks: FRAME | EYE,
            ..GLITCH
        }
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let mut g = Grid::new();
        for (r, line) in (2..).zip(PANIC.iter().take((t * 5.0) as usize + 1)) {
            draw::put(&mut g, r, 3, head(line, ctx.cols - 4), draw::GREY);
        }
        if t > 7.0 {
            let text = ctx.say("just kidding.");
            draw::put(&mut g, 4 + PANIC.len() as i32, 3, head(&text, ((t - 7.0) * 9.0) as i32), draw::WHITE);
        }
        g
    }
}

struct Wave;

impl Scene for Wave {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "wave",
            smooth: true,
            help: "a slow wave runs through the text",
            level: 2,
            length: 5.0,
            hooks: FRAME,
            ..GLITCH
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let a = 3.0 * draw::fade_edge(t, 5.0, 1.5);
        draw::moved(grid, &mut ctx.loose, |r, _| (0.0, a * (r as f64 * 0.6 + t * 4.0).sin()))
    }
}
