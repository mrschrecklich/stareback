//! The old internet, German childhood television and the sponge.
use crate::grid::{hex, len, Colour, Grid, Pos};

use super::draw::{self, hash};
use super::scene::*;

const SPONGE: Colour = hex("#f2e05a");

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Box::new(Modem),
        Box::new(Messenger::default()),
        Box::new(Minesweeper::default()),
        Whisper::new(
            Meta {
                name: "download",
                help: "a download from another time",
                pack: "internet",
                length: 12.0,
                ..WHISPER
            },
            &["song_FINAL_real(2).mp3.exe  99%  4 days remaining"],
        )
        .boxed(),
        // --- German childhood: German only where the original is ---
        Box::new(Moorhuhn),
        Whisper::new(
            Meta {
                name: "abschalten",
                help: "late at night, a friendly suggestion",
                pack: "childhood",
                level: 1,
                weight: 4.0,
                length: 10.0,
                ..WHISPER
            },
            SWITCH_OFF_LINES,
        )
        .ready(|ctx| ctx.wall.hour >= 23 || ctx.wall.hour < 4)
        .boxed(),
        PanelText::new(
            Meta {
                name: "brot",
                help: "a depressed loaf of bread takes over the panel",
                pack: "childhood",
                level: 2,
                length: 11.0,
                kind: Kind::Mood,
                ..PANEL_TEXT
            },
            bread,
        )
        .look(|_, _| Some((0.0, 1400.0)))
        .boxed(),
        Box::new(TestCard),
        Box::new(SameProcedure),
        // --- the sponge ---
        Card::new(
            Meta {
                name: "time-card",
                help: "after a break: some time later",
                pack: "spongebob",
                event: "return",
                level: 1,
                rest: 1800.0,
                length: 5.0,
                ..CARD
            },
            time_card,
        )
        .colour(SPONGE)
        .centred()
        .boxed(),
        Lie::new(
            Meta {
                name: "mayonnaise",
                help: "one line of the panel is about an instrument",
                pack: "spongebob",
                level: 1,
                weight: 1.5,
                ..LIE
            },
            MAYONNAISE_LIES,
        )
        .boxed(),
        Whisper::new(
            Meta {
                name: "bereit",
                help: "ready for work, less so every day of the week",
                pack: "spongebob",
                event: "boot",
                level: 1,
                rest: 6.0 * HOUR,
                ..WHISPER
            },
            &[],
        )
        .colour(SPONGE)
        .text(|ctx| READY[ctx.wall.weekday() as usize].into())
        .boxed(),
        Box::new(BrainFire::default()),
    ]
}

// how "Löwenzahn" ended
const SWITCH_OFF_LINES: &[&str] = &["Ja, und ihr, ihr könnt jetzt ... genau ... abschalten."];

struct Modem;

impl Scene for Modem {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "modem",
            help: "the panel loads line by line, until somebody picks up the phone",
            pack: "internet",
            level: 2,
            length: 16.0,
            hooks: FRAME,
            ..SCENE
        }
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        if t >= 13.0 {
            return g;
        }
        let (r0, c0, h, w) = ctx.panel;
        let status = if t < 2.0 {
            "ATDT 0191011"
        } else if t < 10.0 {
            "CONNECT 56000"
        } else {
            "NO CARRIER"
        };
        let shown = ((t.min(10.0) - 2.0) * h as f64 / 11.0).max(0.0);
        let row = r0 + shown as i32; // the one that is loading; those above it are there
        g.retain(|(r, c), _| {
            let loaded = r < row || r == row && ((c - c0) as f64) < shown % 1.0 * w as f64;
            c < c0 || !(r0..r0 + h).contains(&r) || loaded
        });
        draw::put(&mut g, (r0 - 2).max(0), c0, status, draw::GREEN);
        if t > 10.0 {
            let text = ctx.say("Mom picked up the phone.");
            draw::put(&mut g, (row + 1).min(ctx.rows - 1), c0, &text, draw::GREY);
        }
        g
    }
}

#[derive(Default)]
struct Messenger {
    message: Vec<String>,
    at: Pos,
}

const FLOWER: [&str; 4] = ["  _ _  ", " (_|_) ", "(_ O _)", " (_|_) "];

impl Scene for Messenger {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "icq",
            help: "a flower and a message from user 1000000",
            pack: "internet",
            level: 1,
            length: 9.0,
            hooks: FRAME,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let text = ctx.pick(&[
            "hey, asl?",
            "are you still using this wallpaper",
            "brb, my mom needs the phone",
        ]);
        self.message = draw::boxed(&[text], "1000000");
        self.at = ctx.spot((draw::size(&self.message).0 + 9, 5));
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = self.at;
        draw::art(&mut g, r, c, &FLOWER, if t > 0.6 { draw::GREEN } else { draw::RED });
        draw::put(&mut g, r + 4, c, "uh-oh!", draw::YELLOW);
        if t > 1.2 {
            draw::art_solid(&mut g, r, c + 9, &self.message, draw::WHITE);
        }
        g
    }
}

#[derive(Default)]
struct Minesweeper {
    mines: Vec<Pos>,
    order: Vec<Pos>, // the cells it opens, the last one a mine
    at: Pos,
}

const FIELD: (i32, i32) = (16, 9); // columns, rows

/// How many cells are open by then.
fn opened(t: f64) -> usize {
    (t * 2.1) as usize + 1
}

impl Scene for Minesweeper {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "minesweeper",
            help: "the eye plays, and loses",
            pack: "internet",
            level: 2,
            length: 16.0,
            hooks: FRAME | LOOK,
            ..SCENE
        }
    }

    fn start(&mut self, ctx: &mut Ctx) {
        let (w, h) = FIELD;
        let cells: Vec<Pos> = (0..w * h).map(|i| (i / w, i % w)).collect();
        self.mines = ctx.rng.sample(&cells, 22);
        self.order = cells.into_iter().filter(|p| !self.mines.contains(p)).collect();
        ctx.rng.shuffle(&mut self.order);
        self.order.truncate(24);
        self.order.push(*ctx.rng.choice(&self.mines));
        self.at = ctx.spot((w * 2 + 3, h + 3));
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        let (r, c) = *self.order.get(opened(t) - 1).or(self.order.last())?;
        let (dx, dy) = ctx.toward((self.at.0 + 2 + r) as f64, (self.at.1 + 2 + 2 * c) as f64);
        Some((dx * 1.6, dy * 1.6))
    }

    fn frame(&mut self, _: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let ((w, h), (r0, c0)) = (FIELD, self.at);
        let n = opened(t).min(self.order.len());
        let (open, lost) = (&self.order[..n], n == self.order.len());
        let sign = |p: Pos| {
            if lost && self.mines.contains(&p) {
                return '*';
            }
            if !open.contains(&p) {
                return '■';
            }
            match self.mines.iter().filter(|m| (m.0 - p.0).abs() <= 1 && (m.1 - p.1).abs() <= 1).count() {
                0 => '.',
                near => (b'0' + near as u8) as char,
            }
        };
        let row = |r: i32| (0..w).map(|c| sign((r, c)).to_string()).collect::<Vec<_>>().join(" ");
        let face = if lost { "X(" } else { ":)" };
        let mut rows = vec![format!("{:15}{face}", "")]; // in the middle
        rows.extend((0..h).map(row));
        draw::art_solid(&mut g, r0, c0, &draw::boxed(&rows, ""), draw::GREY);
        for p in (0..w * h).map(|i| (i / w, i % w)) {
            let ch = sign(p);
            let colour = match ch {
                '*' | '3' => draw::RED,
                '2' => draw::GREEN,
                '1'..='8' => draw::CYAN,
                _ => continue,
            };
            g.set((r0 + 2 + p.0, c0 + 2 + 2 * p.1), ch, colour);
        }
        g
    }
}

struct Moorhuhn;

const MOORHUHN: Meta = Meta {
    name: "moorhuhn",
    smooth: true,
    help: "a chicken crosses the wallpaper, and the eye loses its mind",
    pack: "childhood",
    kind: Kind::Message,
    level: 2,
    length: 11.0,
    weight: 1.3,
    hooks: FRAME | LOOK,
    ..EYE_SCENE
};
const BIRD: [[&str; 3]; 2] = [["  __   ", "\\/ o)> ", " \\__/  "], ["  __   ", "-- o)> ", " /\\_/  "]];

/// (row, col) of the chicken.
fn bird_at(ctx: &Ctx, t: f64) -> (f64, f64) {
    let c = -8.0 + (ctx.cols + 16) as f64 * t / MOORHUHN.length;
    (ctx.rows as f64 * 0.16 + 2.5 * (t * 2.2).sin(), c)
}

impl Scene for Moorhuhn {
    fn meta(&self) -> &Meta {
        &MOORHUHN
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (r, c) = bird_at(ctx, t);
        let bird = &BIRD[(t * 6.0) as usize % 2];
        draw::float_solid(&mut g, &mut ctx.loose, r, c, bird, hex("#c98b4a"));
        g
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        let (r, c) = bird_at(ctx, t);
        let (dx, dy) = ctx.toward(r, c);
        let shake = 260.0 * (t * 19.0).sin();
        Some((dx * 1.6 + shake, dy * 1.6 + shake * 0.5))
    }
}

fn bread(ctx: &mut Ctx) -> Vec<TextRow> {
    let mut rows = vec![
        vec![(0, "brot".into(), ctx.accent), (4, "@".into(), draw::WHITE), (5, "wand".into(), ctx.accent)],
        text_row("---------", draw::WHITE),
    ];
    let facts = [
        ("OS", "Mist"),
        ("Kernel", "Mist"),
        ("Theme", "Raufaser"),
        ("Arme", "sehr kurz"),
        ("Hobby", "die Südwand anstarren"),
        ("Fazit", "Mist"),
    ];
    for (key, value) in facts {
        rows.push(vec![(0, key.into(), ctx.accent), (len(key), format!(": {value}"), draw::WHITE)]);
    }
    rows
}

struct TestCard;

const TEST_CARD: Meta = Meta {
    name: "testbild",
    help: "the television test card, around three in the morning",
    pack: "childhood",
    level: 2,
    length: 15.0,
    weight: 8.0,
    hush: true,
    hooks: FRAME | EYE,
    ..SCENE
};
const BARS: [Colour; 7] = [
    hex("#9a9a94"),
    hex("#9a962e"),
    hex("#2e9696"),
    hex("#2e962e"),
    hex("#962e96"),
    hex("#962e2e"),
    hex("#2e2e96"),
];

impl Scene for TestCard {
    fn meta(&self) -> &Meta {
        &TEST_CARD
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        ctx.wall.hour == 3
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let f = draw::fade_edge(t, TEST_CARD.length, 2.5);
        let (r0, c0, h, w) = ctx.content();
        let mut g = Grid::with_room(r0, c0, h, w);
        for r in r0..r0 + h {
            for c in c0..c0 + w {
                let k = ((c - c0) * 7 / w) as usize;
                let colour = if (r as f64) < r0 as f64 + h as f64 * 0.7 {
                    BARS[k]
                } else if (r as f64) < r0 as f64 + h as f64 * 0.8 {
                    BARS[6 - k]
                } else {
                    hex("#3a3a3a")
                };
                g.set((r, c), '█', draw::mix(ctx.bg, colour, f));
            }
        }
        let text = ctx.say(" SENDESCHLUSS ");
        let (r, c) = (r0 + (h as f64 * 0.9) as i32, c0 + (w - len(&text)).div_euclid(2));
        draw::put_solid(&mut g, r, c, &text, draw::mix(ctx.bg, draw::WHITE, f));
        g
    }
}

struct SameProcedure;

const SAME_PROCEDURE: Meta = Meta {
    name: "same-procedure",
    smooth: true,
    help: "31 December only: the same tiger, every time",
    pack: "childhood",
    kind: Kind::Message,
    level: 1,
    length: 24.0,
    weight: 20.0,
    rest: HOUR,
    hooks: FRAME | LOOK,
    ..EYE_SCENE
};

/// Four courses: the small butler goes there and back, over the tiger's head. Gives the width of
/// his way, how far along it he is, whether he is at the tiger, and the course.
fn walk(ctx: &Ctx, t: f64) -> (i32, f64, bool, i32) {
    let w = (ctx.cols - 12).min(70);
    let (leg, u) = ((t / 3.0).floor() as i32, (t / 3.0).rem_euclid(1.0));
    let x = if leg % 2 == 0 { u } else { 1.0 - u };
    (w, x * w as f64, (x - 0.5).abs() < 0.06, leg)
}

impl Scene for SameProcedure {
    fn meta(&self) -> &Meta {
        &SAME_PROCEDURE
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        ctx.eye_box.is_some() && (ctx.wall.date.month, ctx.wall.date.day) == (12, 31)
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, mut g: Grid) -> Grid {
        let (w, x, trip, leg) = walk(ctx, t);
        let r = ctx.rows - 3;
        let c0 = (ctx.cols - w).div_euclid(2);
        draw::put(&mut g, r + 1, c0 + w.div_euclid(2) - 6, "~~~~(=^.^=)", draw::ORANGE);
        let hop = if leg == 3 && trip { 2.0 } else { 0.0 }; // the fourth time it jumps over. almost
        let man = if trip && hop == 0.0 { ["(o)", " \\_"] } else { ["(o)", "/|\\"] };
        draw::float_solid(&mut g, &mut ctx.loose, (r - 1) as f64 - hop, c0 as f64 + x, &man, draw::WHITE);
        let text = ctx.say("The same procedure as every year.");
        let c = (ctx.cols - len(&text)).div_euclid(2);
        draw::dissolve(&mut g, r - 4, c, &text, draw::GREY, t - 2.0, SAME_PROCEDURE.length - 3.0, 0);
        g
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        let (w, x, ..) = walk(ctx, t);
        let (dx, dy) = ctx.toward((ctx.rows - 3) as f64, (ctx.cols - w).div_euclid(2) as f64 + x);
        Some((dx * 1.6, dy * 1.6))
    }
}

fn time_card(ctx: &mut Ctx) -> Vec<String> {
    let minutes = ctx.away / 60.0;
    let text = if minutes < 60.0 {
        "A few moments later"
    } else if minutes < 600.0 {
        "Many hours later"
    } else {
        "One eternity later"
    };
    let rows = draw::fit_big(text, ctx.cols - 10);
    let (w, _) = draw::size(&rows);
    let wave: String = (0..w).map(|i| if i / 3 % 2 == 0 { '~' } else { '-' }).collect();
    let mut card = vec![wave.clone(), String::new()];
    card.extend(rows.iter().map(|x| draw::ljust(x, w, ' ')));
    card.extend([String::new(), wave]);
    card
}

const ANY: &[&str] = &["OS", "Host", "Kernel", "Shell", "Theme", "Icons", "Font", "Locale", "Packages", "DE", "WM"];
const MAYONNAISE_LIES: &[LieLine] = &[
    (ANY, "mayonnaise (not an instrument)"),
    (ANY, "horseradish (not an instrument either)"),
    (ANY, "Nein, hier ist Patrick."),
    (ANY, "a secret formula"),
];

// Monday first
const READY: [&str; 7] = [
    "I'm ready! I'm ready! I'm ready!",
    "I'm ready! I'm ready.",
    "I'm ready.",
    "I'm... ready.",
    "I'm here.",
    "It is Saturday. Ready for what?",
    "Sunday. Go away.",
];

#[derive(Default)]
struct BrainFire {
    at: Pos,
}

const BRAIN_FIRE: Meta = Meta {
    name: "brain-fire",
    smooth: true,
    help: "high load: small eyes run around burning files and look for your name",
    pack: "spongebob",
    level: 2,
    length: 14.0,
    weight: 4.0,
    hooks: FRAME | EYE,
    ..SCENE
};
const SHOUTS: [&str; 4] =
    ["What's the name?!", "We threw out the name!", "EVERYTHING IS ON FIRE", "Who filed these?!"];

impl Scene for BrainFire {
    fn meta(&self) -> &Meta {
        &BRAIN_FIRE
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        ctx.cpu > 70.0
    }

    fn start(&mut self, ctx: &mut Ctx) {
        self.at = ctx.middle((74, 13));
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, grid: Grid) -> Grid {
        let mut g = draw::tint(grid, ctx.bg, 0.75);
        let (r0, c0) = self.at;
        draw::clear(&mut g, r0 - 1, 0, 15, ctx.cols);
        // cabinets on fire
        for k in 0..6 {
            let c = c0 + k * 13;
            draw::art(&mut g, r0 + 6, c, &["┌──────┐", "│ ──── │", "│ ──── │", "└──────┘"], draw::GREY);
            for i in 0..8 {
                for j in 0..1 + (hash(k * 8 + i, (t * 5.0) as i32, 0, 3) % 5) as i32 {
                    let flame = ['^', '*', '\''][((i + j) % 3) as usize];
                    g.set((r0 + 5 - j, c + i), flame, draw::mix(draw::RED, draw::YELLOW, j as f64 / 5.0));
                }
            }
        }
        // and the staff
        for k in 0..5 {
            let way = if k % 2 != 0 { 1.0 } else { -1.0 };
            let x = c0 as f64 + (t * (9 + 3 * k) as f64 * way + (k * 17) as f64).rem_euclid(72.0);
            let face = if (t * 4.0 + k as f64) as i32 % 2 != 0 { "(o_o)" } else { "(O_O)" };
            draw::float(&mut ctx.loose, (r0 + 11) as f64, x, &[face], draw::WHITE);
        }
        let text = if t > BRAIN_FIRE.length - 3.0 {
            format!("It's {}!", ctx.user)
        } else {
            SHOUTS[(t / 2.8) as usize % 4].to_string()
        };
        draw::put(&mut g, r0 + 13, c0 + (74 - len(&text)).div_euclid(2), &text, draw::YELLOW);
        g
    }
}
