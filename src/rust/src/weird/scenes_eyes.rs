//! What the eye and the swarm do on their own, and the angel.
use std::f64::consts::PI;

use crate::eye::Pupil;
use crate::grid::{hex, len, round, Colour, Grid};

use super::draw::{self, hash};
use super::scene::*;

pub fn scenes() -> Vec<Box<dyn Scene>> {
    vec![
        Box::new(Reading),
        Box::new(Gaze(STARE, |_| (0.0, 0.0))),
        Box::new(Gaze(BEHIND_YOU, |t| {
            if (1.0 < t && t < 2.4) || (3.6 < t && t < 6.0) {
                (1500.0, -900.0)
            } else {
                (0.0, 0.0)
            }
        })),
        Box::new(Gaze(BACK_CREEPY, |_| (0.0, 0.0))),
        Box::new(OtherPupil(Meta {
            name: "slit-pupil",
            help: "a cat's pupil for a while",
            level: 1,
            pupil: Pupil::Slit,
            ..PUPIL
        })),
        Box::new(OtherPupil(Meta {
            name: "double-pupil",
            help: "two pupils in one eye",
            level: 2,
            pupil: Pupil::Double,
            ..PUPIL
        })),
        Box::new(ClockPupil),
        Box::new(Synchrony),
        Whisper::new(
            Meta {
                name: "rival",
                help: "the eye that does not follow the cursor has found friends",
                level: 3,
                rest: DAY,
                ..WHISPER
            },
            &[
                "{n} of us look at you now, not at the cursor.",
                "The big one does not know about us yet. We are {n}.",
            ],
        )
        .ready(|ctx| ctx.swarm.as_ref().is_some_and(|s| s.rebels() > 1))
        .fill(|ctx, text| text.replace("{n}", &ctx.swarm.as_ref().map_or(1, |s| s.rebels().max(1)).to_string()))
        .boxed(),
        Whisper::new(
            Meta {
                name: "dizzy",
                help: "circle the eye three times",
                event: "circled",
                level: 1,
                rest: 600.0,
                ..WHISPER
            },
            &[
                "please. stop. circling.",
                "I felt that in every cell.",
            ],
        )
        .boxed(),
        Box::new(Angel),
    ]
}

struct Reading;

const READING: Meta = Meta {
    name: "reading",
    help: "it stops following you and reads the panel, line by line",
    level: 1,
    length: 16.0,
    still: true,
    weight: 2.0,
    hooks: LOOK,
    ..EYE_SCENE
};

impl Scene for Reading {
    fn meta(&self) -> &Meta {
        &READING
    }

    fn look(&mut self, ctx: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        let rows: Vec<_> = ctx.panel_rows.iter().filter(|r| !r.2.trim().is_empty()).collect();
        let per = READING.length / rows.len() as f64;
        let (r, c, text) = rows.get((t / per) as usize).or(rows.last())?;
        let (dx, dy) = ctx.toward(*r as f64, *c as f64 + len(text) as f64 * (t / per).rem_euclid(1.0));
        Some((dx * 2.2, dy * 2.2)) // exaggerated, or the text is too near to notice
    }
}

/// Only looks somewhere: pixels (x, y) from its centre at second t, whatever the cursor does.
struct Gaze(Meta, fn(f64) -> (f64, f64));

const STARE: Meta = Meta {
    name: "stare",
    help: "it ignores the cursor and looks straight at you",
    level: 1,
    length: 12.0,
    still: true,
    weight: 2.0,
    hooks: LOOK,
    ..EYE_SCENE
};
const BEHIND_YOU: Meta = Meta {
    name: "behind-you",
    help: "it looks past you, twice",
    level: 2,
    length: 7.0,
    still: true,
    hooks: LOOK,
    ..EYE_SCENE
};
const BACK_CREEPY: Meta = Meta {
    name: "back-creepy",
    help: "after a break: it had been looking at that spot already",
    event: "return",
    tones: &["creepy"],
    level: 1,
    length: 6.0,
    still: true,
    rest: 1800.0,
    hooks: LOOK,
    ..EYE_SCENE
};

impl Scene for Gaze {
    fn meta(&self) -> &Meta {
        &self.0
    }

    fn look(&mut self, _: &mut Ctx, t: f64) -> Option<(f64, f64)> {
        Some(self.1(t))
    }
}

/// A scene whose eye has another pupil; the engine hands `Meta::pupil` to the eye.
struct OtherPupil(Meta);

impl Scene for OtherPupil {
    fn meta(&self) -> &Meta {
        &self.0
    }
}

struct ClockPupil;

impl Scene for ClockPupil {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "clock-pupil",
            help: "a tiny clock in the pupil, showing the right time",
            level: 2,
            length: 20.0,
            hooks: EYE,
            ..EYE_SCENE
        }
    }

    fn eye(&mut self, ctx: &mut Ctx, _: f64, mut g: Grid) -> Grid {
        let (r, c) = iris_centre(&g, ctx);
        let (r, c) = (round(r), round(c));
        draw::clear(&mut g, r, c - 3, 1, 7);
        draw::put(&mut g, r, c - 2, &ctx.wall.strftime("%H:%M"), draw::WHITE);
        g
    }
}

struct Synchrony;

impl Scene for Synchrony {
    fn meta(&self) -> &Meta {
        &Meta {
            name: "synchrony",
            help: "all the small eyes blink at once, then not at all",
            kind: Kind::Mood,
            level: 2,
            length: 5.0,
            still: true,
            rest: HOUR,
            ..SCENE
        }
    }

    fn ready(&self, ctx: &Ctx) -> bool {
        ctx.swarm.is_some()
    }

    fn start(&mut self, ctx: &mut Ctx) {
        if let Some(swarm) = &mut ctx.swarm {
            swarm.synchrony(ctx.now);
        }
    }
}

/// Wheels within wheels, full of eyes round about, and six wings (Ezekiel 1, Isaiah 6).
struct Angel;

const ANGEL: Meta = Meta {
    name: "angel",
    help: "a biblically accurate angel. be not afraid",
    level: 3,
    length: 20.0,
    smooth: true,
    weight: 1.2,
    rest: 5.0 * DAY,
    hush: true,
    hooks: FRAME | EYE,
    ..SCENE
};
const GOLD: Colour = hex("#e8c56a");

impl Scene for Angel {
    fn meta(&self) -> &Meta {
        &ANGEL
    }

    fn eye(&mut self, _: &mut Ctx, _: f64, _: Grid) -> Grid {
        Grid::new()
    }

    fn frame(&mut self, ctx: &mut Ctx, t: f64, _: Grid) -> Grid {
        let f = draw::fade_edge(t, ANGEL.length, 2.5);
        let mut g = Grid::with_room(0, 0, ctx.rows, ctx.cols);
        let (cy, cx) = ((ctx.rows - 7) as f64 / 2.0, ctx.cols as f64 / 2.0);
        let size = (cy - 1.0).min(ctx.cols as f64 / 5.2) * (0.7 + 0.3 * f); // in rows; a cell is twice as high
        let body = Body {
            cy,
            cx,
            size,
            t,
            gold: draw::mix(ctx.bg, GOLD, f),
            pale: draw::mix(ctx.bg, draw::WHITE, f),
            dim: draw::mix(ctx.bg, GOLD, 0.4 * f),
        };
        // light behind it all
        for i in 0..36 {
            let a = 2.0 * PI * i as f64 / 36.0 + t * 0.05;
            for k in (size * 0.9) as i32..(size * 1.5) as i32 {
                if hash(i, k, (t * 2.0) as i32, 8) % 5 < 2 {
                    let at = (round(cy + k as f64 * a.sin()), round(cx + (2 * k) as f64 * a.cos()));
                    g.set(at, '·', body.dim);
                }
            }
        }
        body.wings(&mut g);
        // the wheels: rings seen from a turning side, each at its own speed
        for (n, (scale, speed, tilt)) in (0..).zip([(1.0, 0.55, 0.0), (0.86, -0.75, 1.1), (0.72, 0.95, 2.2)]) {
            body.wheel(&mut g, n, size * scale, speed, tilt);
        }
        body.heart(&mut g, ctx);
        if t > 5.0 {
            let rows = draw::fit_big(&ctx.say("BE NOT AFRAID"), ctx.cols - 4);
            let (w, h) = draw::size(&rows);
            let colour = draw::mix(ctx.bg, draw::WHITE, f.min((t - 5.0) / 2.0));
            let (r, c) = (ctx.rows - h - 1, (ctx.cols - w).div_euclid(2).max(0));
            draw::clear(&mut g, r - 1, c - 2, h + 2, w + 4);
            draw::art(&mut g, r, c, &rows, colour);
        }
        g
    }
}

/// The angel at one moment.
struct Body {
    cy: f64,
    cx: f64,
    size: f64,
    t: f64,
    gold: Colour,
    pale: Colour,
    dim: Colour,
}

impl Body {
    fn wheel(&self, g: &mut Grid, n: i32, r: f64, speed: f64, tilt: f64) {
        let squash = 0.25 + 0.75 * (self.t * speed * 0.6 + tilt).cos().abs();
        let (sl, cl) = (self.t * speed * 0.35 + tilt).sin_cos();
        let turn = self.t * speed;
        let at = |a: f64, k: f64| {
            let (x, y) = (r * k * a.cos(), r * k * squash * a.sin());
            (round(self.cy + x * sl + y * cl), round(self.cx + 2.0 * (x * cl - y * sl)))
        };
        let steps = (r * 14.0) as i32;
        for i in 0..steps {
            let a = 2.0 * PI * i as f64 / steps as f64;
            g.set(at(a, 1.0), '#', self.gold);
            g.set(at(a, 0.92), '=', self.gold);
        }
        let count = 10 + 2 * n;
        for i in 0..count {
            let (y, x) = at(2.0 * PI * i as f64 / count as f64 + turn * 0.5, 0.96);
            let shut = hash(i, n, (turn * 3.0) as i32, 2) % 9 == 0;
            draw::put_solid(g, y, x - 2, if shut { "(---)" } else { "( o )" }, self.pale);
        }
    }

    fn wings(&self, g: &mut Grid) {
        let (size, flap) = (self.size, (self.t * 1.3).sin());
        for (side, edge) in [(-1.0, '\\'), (1.0, '/')] {
            // up, out, down: six in all
            for (base, way, long) in [(-0.75, 1.0, 1.4), (-0.05, -1.0, 1.55), (0.65, 1.0, 1.4)] {
                let a: f64 = base + 0.16 * flap * way;
                let length = size * long;
                for j in 0..(length * 2.0) as i32 {
                    let u = j as f64 / (length * 2.0);
                    let y = self.cy + length * u * a.sin() - size * 0.35 * (PI * u).sin();
                    let x = self.cx + side * 2.0 * length * u * a.cos();
                    let feather = size * 0.42 * (PI * (u * 1.05).min(1.0)).sin() * (0.6 + 0.4 * u);
                    for d in 0..=feather as i32 {
                        let ch = if (j + d) % 3 != 0 { edge } else { '|' };
                        let at = (round(y + d as f64), round(x + side * d as f64 * 0.6));
                        g.set(at, ch, if d == 0 { self.pale } else { self.dim });
                    }
                }
            }
        }
    }

    fn heart(&self, g: &mut Grid, ctx: &Ctx) {
        let ry = (self.size * 0.36).max(3.0);
        let rx = ry * 2.6;
        let (px, py) = ctx.pointer;
        let (dx, dy) = (px / ctx.cw as f64 - self.cx, (py / ctx.ch as f64 - self.cy) * 2.0);
        let d = match dx.hypot(dy) {
            0.0 => 1.0,
            d => d,
        };
        let lid = if self.t % 5.0 < 0.25 { 0.12 } else { 1.0 };
        for r in -(ry as i32) - 1..ry as i32 + 2 {
            for c in -(rx as i32) - 1..rx as i32 + 2 {
                let q = (r as f64 / (ry * lid)).powi(2) + (c as f64 / rx).powi(2);
                if q > 1.12 {
                    continue;
                }
                let pos = (round(self.cy) + r, round(self.cx) + c);
                g.remove(pos);
                let (ey, ex) = ((r * 2) as f64 - dy / d * ry * 0.5, c as f64 - dx / d * rx * 0.3);
                let rad = ey.hypot(ex) / ry;
                if q > 0.86 {
                    g.set(pos, '@', self.gold);
                } else if rad < 0.38 {
                    continue; // the pupil stays empty
                } else if rad < 0.95 {
                    g.set(pos, if hash(r, c, 0, 1) % 3 != 0 { '%' } else { '*' }, self.gold);
                } else if hash(r, c, 0, 2) % 4 == 0 {
                    g.set(pos, '.', self.pale);
                }
            }
        }
    }
}
