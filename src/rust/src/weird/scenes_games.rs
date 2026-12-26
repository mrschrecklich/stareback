//! Nods to games.
use crate::grid::{hex, len, Loose, Colour, Grid, Pos};

use super::draw::{self, hash, head};
use super::scene::*;

const GAME: Meta = Meta { pack: "games", ..SCENE };
const GAME_CARD: Meta = Meta { pack: "games", ..CARD };
const GAME_WHISPER: Meta = Meta { pack: "games", ..WHISPER };

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Whisper::new(
            Meta {
                name: "finally-awake",
                help: "after a boot",
                event: "boot",
                rest: HOUR,
                length: 9.0,
                ..GAME_WHISPER
            },
            &["Hey, you. You're finally awake."],
        )
        .colour(draw::WHITE)
        .boxed(),
        Box::new(WildApp::default()),
        Card::new(
            Meta {
                name: "you-died",
                help: "after a program has crashed",
                event: "crash",
                level: 1,
                rest: 600.0,
                length: 6.0,
                ..GAME_CARD
            },
            |ctx| draw::fit_big(&ctx.say("you died"), ctx.cols - 4),
        )
        .colour(hex("#8f1d17"))
        .boxed(),
        Card::new(
            Meta { name: "bonfire", help: "after a break", event: "return", rest: 4.0 * HOUR, ..GAME_CARD },
            |ctx| draw::fit_big(&ctx.say("bonfire lit"), ctx.cols - 4),
        )
        .colour(hex("#e0a050"))
        .boxed(),
        Box::new(Alert),
        Box::new(Pong::default()),
        Box::new(Tetris),
        Box::new(Snake::default()),
        Whisper::new(Meta { name: "arrow-knee", help: "a guard remembers", ..GAME_WHISPER }, GUARD_LINES).boxed(),
        Box::new(Creeper::default()),
    ]
}

#[rustfmt::skip]
const GUARD_LINES: &[&str] = &[
    "I used to be a screensaver like you. Then I took a pixel to the knee.",
    "It's dangerous to go online alone. Take this: ─┼───",
    "The cake is a wallpaper.",
];

#[derive(Default)]
struct WildApp {
    frame: Vec<String>,
    at: Pos,
    done: String,
}

impl Scene for WildApp {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "wild-app",
            help: "a wild program appears",
            event: "app",
            length: 9.0,
            rest: 6.0 * HOUR,
            hooks: FRAME,
            ..GAME
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let name = if ctx.app_name.is_empty() { "CURSOR".into() } else { ctx.app_name.to_uppercase() };
        let name = head(&name, 18);
        let rows = [
            ctx.say(&format!("A wild {name} appeared!")),
            String::new(),
            ctx.say("> FIGHT      BAG"),
            ctx.say("  CLOSE      RUN"),
        ];
        self.frame = draw::boxed(&rows, "");
        self.at = ctx.spot(draw::size(&self.frame));
        self.done = ctx.say(&format!("{name} used UPDATE. It's not very effective."));
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        draw::art_solid(&mut g, r, c, &self.frame, draw::WHITE);
        if t > 4.5 {
            let text = head(&self.done, ((t - 4.5) * 25.0) as i32);
            draw::put(&mut g, r + self.frame.len() as i32, c, text, draw::GREY);
        }
        g
    }
}

struct Alert;

impl Scene for Alert {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "alert",
            help: "you move after a long rest, and the eye is startled",
            pack: "games",
            kind: Kind::Message,
            event: "alert",
            level: 1,
            rest: 1800.0,
            length: 2.2,
            hooks: FRAME,
            ..EYE_SCENE
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let Some((r, c, _, w)) = ctx.eye_box else { return g };
        let jump = (0.1 < t && t < 0.35) as i32;
        let colour = draw::mix(ctx.bg, draw::RED, draw::fade_edge(t, 2.2, 0.3));
        draw::art(&mut g, (r - 6 - jump).max(0), c + w / 2, &draw::big("!"), colour);
        g
    }
}

/// The ball, the two eyes' rows and the points; the frame's size gives the units.
struct Game {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    eyes: [f64; 2],
    points: [i32; 2],
    t: f64,
}

impl Game {
    /// Move on to `t` in a field of `h` x `w` cells.
    fn step(&mut self, t: f64, h: f64, w: f64) {
        let dt = (t - self.t).min(0.2);
        self.t = t;
        self.x += self.vx * dt;
        self.y += self.vy * dt;
        if !(1.0 < self.y && self.y < h - 2.0) {
            self.vy = self.vy.copysign(h / 2.0 - self.y);
        }
        // the right one is slower, so it misses at times
        for (eye, speed) in self.eyes.iter_mut().zip([9.0, 7.0]) {
            *eye += (self.y - *eye).min(speed * dt).max(-speed * dt);
        }
        for (side, edge) in [(0, 6.0), (1, w - 7.0)] {
            if if side == 0 { self.x < edge } else { self.x > edge } {
                let off = self.y - self.eyes[side];
                if off.abs() < 2.6 {
                    self.vx = -self.vx * 1.04;
                    self.vy += off * 4.0;
                    self.x = edge;
                } else {
                    self.points[1 - side] += 1;
                    (self.x, self.y) = (w / 2.0, h / 2.0);
                    (self.vx, self.vy) = (if side == 1 { 30.0 } else { -30.0 }, 7.0);
                }
            }
        }
    }
}

#[derive(Default)]
struct Pong {
    game: Option<Game>,
}

impl Scene for Pong {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "pong",
            smooth: true,
            help: "two eyes play with a pupil",
            length: 22.0,
            hush: true,
            hooks: FRAME | EYE,
            ..GAME
        }
    }

    fn start(&mut self, _: &mut Ctx) {
        self.game = None;
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let (h, w) = ((ctx.rows - 4).min(22), (ctx.cols - 6).min(90));
        let (r0, c0) = ctx.middle((w, h));
        let (fh, fw) = (h as f64, w as f64);
        let s = self.game.get_or_insert(Game {
            x: fw / 2.0,
            y: fh / 2.0,
            vx: 30.0,
            vy: 9.0,
            eyes: [fh / 2.0; 2],
            points: [0, 0],
            t,
        });
        s.step(t, fh, fw);
        let mut g = Grid::new();
        for r in (0..h).step_by(2) {
            draw::put(&mut g, r0 + r, c0 + w / 2, "┊", draw::DIM);
        }
        for c in 0..w {
            draw::put(&mut g, r0 - 1, c0 + c, "─", draw::DIM);
            draw::put(&mut g, r0 + h, c0 + c, "─", draw::DIM);
        }
        for (y, col, eye) in [(s.eyes[0], 0, "(  o)"), (s.eyes[1], w - 5, "(o  )")] {
            let (r, c) = (r0 as f64 + y - 1.0, (c0 + col) as f64);
            draw::float(&mut ctx.loose, r, c, &[" .-. ", eye, " '-' "], ctx.accent);
        }
        draw::float(&mut ctx.loose, r0 as f64 + s.y, c0 as f64 + s.x, &["●"], draw::WHITE);
        let points = format!("{:>3}     {:<3}", s.points[0], s.points[1]);
        draw::put(&mut g, r0, c0 + w / 2 - 6, &points, draw::GREY);
        g
    }
}

struct Tetris;

impl Scene for Tetris {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "tetris",
            smooth: true,
            help: "the panel's lines fall into place, and full ones clear",
            length: 14.0,
            hooks: FRAME,
            ..GAME
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let (r0, c0, h, _) = ctx.panel;
        let rows: Vec<i32> = ctx.panel_rows.iter().rev().filter(|x| !x.2.trim().is_empty()).map(|x| x.0).collect();
        let mut g = grid.clone();
        g.retain(|(r, c), _| !(r0 <= r && r < r0 + h && c >= c0));
        let gone = if t > 9.0 { ((t - 9.0) * 3.0) as i32 } else { 0 }; // cleared from the bottom
        let (_, left, _, wide) = grid.room();
        for (i, r) in (0..).zip(&rows) {
            let since = t - i as f64 * 0.32;
            if i < gone || since < 0.0 {
                continue;
            }
            let y = (since * 26.0).min((r + gone) as f64).min((r0 + h - 1) as f64);
            for c in c0..left + wide {
                match grid.get((*r, c)) {
                    Some(v) if y.fract() == 0.0 => g.put((y as i32, c), v),
                    Some(v) => ctx.loose.push(Loose { row: y, col: c as f64, v }),
                    None => (),
                }
            }
        }
        if gone > 0 {
            let n = gone.min(rows.len() as i32).to_string();
            let text = ctx.say("LINES: {n}").replace("{n}", &n);
            draw::put(&mut g, r0 - 2, c0, &text, draw::YELLOW);
        }
        g
    }
}

#[derive(Default)]
struct Snake {
    path: Vec<Pos>,
}

const SNAKE: Meta = Meta {
    name: "snake",
    smooth: true,
    help: "a snake eats the panel, as on an old phone",
    length: 20.0,
    weight: 1.5,
    hooks: FRAME,
    ..GAME
};

impl Scene for Snake {
    fn meta(&self) -> &Meta {
        &SNAKE
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.path.clear();
        for (i, (r, c, text)) in ctx.panel_rows.iter().filter(|x| !x.2.trim().is_empty()).enumerate() {
            let cells = (c - 1..c + len(text) + 2).map(|k| (*r, k));
            if i % 2 == 1 {
                self.path.extend(cells.rev());
            } else {
                self.path.extend(cells);
            }
        }
        if self.path.is_empty() {
            self.path = (0..20).map(|k| (0, k)).collect();
        }
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let path = &self.path;
        let front = (path.len() as f64 * (t / (SNAKE.length - 3.0)).min(1.0)) as usize;
        for p in &path[..front] {
            g.remove(*p);
        }
        let n = 8 + front / 40;
        let body = &path[front.saturating_sub(n)..front];
        for (k, p) in body.iter().enumerate() {
            g.set(*p, if k + 1 < body.len() { '█' } else { '■' }, draw::GREEN);
        }
        if front >= path.len() {
            let (r, c) = path[path.len() - 1];
            draw::put(&mut g, r, (c - 14).max(0), "GAME OVER", draw::GREEN);
        }
        g
    }
}

#[derive(Default)]
struct Creeper {
    at: Pos,
}

const FACE: [&str; 8] = [
    "████████████████",
    "████████████████",
    "██    ████    ██",
    "██    ████    ██",
    "██████    ██████",
    "████        ████",
    "████        ████",
    "████  ████  ████",
];
const LEAVES: Colour = hex("#4c9a3a");

impl Scene for Creeper {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "sss",
            help: "something green arrives behind the panel, hisses, and thinks better of it",
            level: 3,
            length: 8.0,
            hooks: FRAME,
            ..GAME
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.at = ctx.spot((16, 8));
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        let f = draw::fade_edge(t, 8.0, 1.5);
        for (i, line) in (0..).zip(FACE) {
            for (k, _) in (0..).zip(line.chars()).filter(|x| x.1 != ' ') {
                let shade = 0.35 + (hash(i, k / 2, 0, 1) % 25) as f64 / 100.0;
                g.set((r + i, c + k), '▒', draw::mix(ctx.bg, LEAVES, f * (1.0 - shade)));
            }
        }
        if t > 2.5 {
            let text = if t < 5.5 { "sssssss...".into() } else { ctx.say("never mind") };
            draw::dissolve_edge(&mut g, r + 9, c + 3, &text, draw::GREY, t % 2.99, 3.0, 1, 0.4);
        }
        g
    }
}
