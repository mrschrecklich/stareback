//! A real-eye scene as pictures, on an exact clock and without a window: what lies 700x450 pixels
//! around the eye of a 3440x1440 screen, drawn as `paint` draws it.
//!
//! film PACK SCENE LEVEL OUT all|SECONDS,SECONDS,... [WxH CELLWxCELLH]    writes OUT/0000.ppm ...
//! `$STAREBACK_LOOK` (as `black-infrared`) picks the eye.
#[path = "../tests/stage/mod.rs"]
mod stage;

use std::io::Write;

use stareback::font::Font;
use stareback::grid::Grid;
use stareback::real::pack::{Pack, H, W};
use stareback::real::turn::{Real, Turn};
use stareback::weird::LEVELS;
use stage::Stage;

const VIEW: (i32, i32) = (1400, 900);

/// The cursor on the screen at second `t`: rests, crosses the eye, circles it, rests.
fn cursor(t: f64) -> (f64, f64) {
    let path = [(0.0, 1560.0, 520.0), (16.0, 1560.0, 520.0), (16.8, 1500.0, 900.0), (17.7, 700.0, 860.0), (18.3, 640.0, 560.0), (22.0, 640.0, 560.0), (23.0, 2600.0, 300.0), (26.0, 2600.0, 300.0), (27.0, 1000.0, 1200.0)];
    if t > 27.0 {
        let a = (t - 27.0) * 0.7;
        let far = if (t / 9.0) as i32 % 3 == 0 { 0.0 } else { 1.0 };
        return (1185.0 + 700.0 * (a * far).sin(), 660.0 + 420.0 * (a * 1.3 * far).cos());
    }
    let k = path.iter().rposition(|p| p.0 <= t).unwrap_or(0);
    let (a, b) = (path[k], path[(k + 1).min(path.len() - 1)]);
    let f = if b.0 > a.0 { stareback::real::soft(a.0, b.0, t) } else { 0.0 };
    (a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f)
}

fn picture(s: &Stage, font: &mut Font, real: Option<&Real>, own: &Grid, mid: (f64, f64)) -> Vec<u8> {
    let (vw, vh) = VIEW;
    let (x0, y0) = (mid.0 as i32 - vw / 2, mid.1 as i32 - vh / 2);
    let bg = s.engine.cfg.bg.channels();
    let mut out: Vec<u8> = (0..vw * vh).flat_map(|_| bg.map(|v| v as u8)).collect();
    if let (Some(real), Some((tile, unit, _))) = (real.filter(|r| r.light.is_some()), s.engine.tile()) {
        let scale = 2.0 * unit * real.light.unwrap_or(1.0);
        let (r0, c0, h, w) = real.area;
        for y in 0..vh {
            for x in 0..vw {
                let (px, py) = (x + x0, y + y0);
                let (r, c) = (py.div_euclid(s.ch) - r0, px.div_euclid(s.cw) - c0);
                if r < 0 || c < 0 || r >= h || c >= w || real.cover[(r * w + c) as usize] {
                    continue;
                }
                let at = |v: f64, mid: f64, n: usize| ((v + 0.5 - mid) / scale + n as f64 / 2.0 - 0.5).clamp(0.0, (n - 1) as f64);
                let (fx, fy) = (at(px as f64, mid.0, W), at(py as f64, mid.1, H));
                let (i, j) = ((fx as usize).min(W - 2), (fy as usize).min(H - 2));
                let (u, v) = (fx - i as f64, fy - j as f64);
                for k in 0..3 {
                    let p = |j: usize, i: usize| (tile[j * W + i] >> (16 - 8 * k) & 255) as f64;
                    let v = (p(j, i) * (1.0 - u) + p(j, i + 1) * u) * (1.0 - v) + (p(j + 1, i) * (1.0 - u) + p(j + 1, i + 1) * u) * v;
                    out[((y * vw + x) * 3) as usize + k] = (v + 0.5) as u8;
                }
            }
        }
    }
    let text = s.base();
    for ((r, c), v) in text.iter().chain(real.map_or(own, |r| &r.cells).iter()) {
        let b = font.glyph(v.ch);
        for (i, level) in (0..).zip(&b.levels) {
            let (x, y) = (c * s.cw + b.x + i % b.width - x0, r * s.ch + b.y + i / b.width - y0);
            if (0..vw).contains(&x) && (0..vh).contains(&y) {
                for (k, ink) in v.colour.channels().into_iter().enumerate() {
                    let p = &mut out[((y * vw + x) * 3) as usize + k];
                    *p = (*p as i32 + (ink - *p as i32) * *level as i32 / 255) as u8;
                }
            }
        }
    }
    let unit = s.engine.tile().map_or(1.0, |t| t.1);
    let half = (470.0 * unit) as i32;
    let left = (vw / 2 - half).max(0);
    let right = (((s.layout.col0 + s.layout.panel_col) * s.cw) - x0).min(vw / 2 + half).min(vw);
    let whole = out.clone();
    for t in real.iter().flat_map(|r| &r.tears) {
        let y = vh / 2 + t.row * s.ch;
        for y in y.max(0)..(y + t.halves * s.ch / 2).min(vh) {
            for x in left..right {
                for k in 0..3 {
                    let by = t.by * s.cw + if k == 0 { s.cw / 2 } else { 0 };
                    let from = left + (x - left - by).rem_euclid(right - left);
                    out[((y * vw + x) * 3) as usize + k] = whole[((y * vw + from) * 3) as usize + k];
                }
            }
        }
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pack, scene, level, out, times, rest @ ..] = &args[..] else { return Err("usage: see the top of the file".into()) };
    let pair = |t: &str| t.split_once('x').and_then(|(a, b)| Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?)));
    let (w, h) = rest.first().and_then(|r| pair(r)).unwrap_or((3440, 1440));
    let points = rest.get(1).and_then(|p| p.parse().ok()).unwrap_or(12);
    let mut font = Font::new("DejaVu Sans Mono", Some(points), 96.0, |_| points)?;
    let level = LEVELS.iter().find(|l| *l == level).copied().ok_or("no such level")?;
    let mut s = Stage::new(w, h, (font.cw, font.ch), |c| {
        c.weirdness = level;
        for (name, word) in ["real_colour", "real_light"].iter().zip(std::env::var("STAREBACK_LOOK").unwrap_or_default().split('-')) {
            c.set(name, word).unwrap_or(());
        }
    });
    s.engine.give(Turn::new(Pack::open(pack.as_ref())?));
    let i = s.find(scene).ok_or("no such scene")?;
    let lay = s.layout;
    let mid = (
        (lay.col0 as f64 + s.eye.shape.width as f64 / 2.0) * s.cw as f64,
        (lay.row0 as f64 + s.eye.shape.height as f64 / 2.0) * s.ch as f64,
    );
    let want: Option<Vec<f64>> = if times == "all" { None } else { Some(times.split(',').map(|t| t.parse()).collect::<Result<_, _>>()?) };
    // the gaze settles first
    for k in 0..90 {
        let c = cursor(0.0);
        s.eye.step(k as f64 / 30.0, c.0 - mid.0, c.1 - mid.1);
    }
    s.engine.begin(i, 10.0);
    let (mut frame, mut n, mut spent, mut worst) = (0usize, 0usize, 0.0f64, 0.0f64);
    let mut long = f64::INFINITY;
    while (frame as f64) / 30.0 < long {
        let t = frame as f64 / 30.0;
        let c = cursor(t);
        let at = (c.0 - mid.0, c.1 - mid.1);
        let began = std::time::Instant::now();
        let real = s.engine.real(10.0 + t, at, (s.eye.yaw.pos, s.eye.pitch.pos)).ok_or("it did not turn")?;
        let took = began.elapsed().as_secs_f64();
        (spent, worst) = (spent + took, worst.max(took));
        if frame == 0 {
            long = s.engine.real_long().unwrap_or(1.0);
            println!("{scene} at {level}: {long:.1} s");
        }
        let due = want.as_ref().is_none_or(|w| w.get(n).is_some_and(|w| t + 1e-6 >= *w));
        if due {
            let own = Grid::new();
            let px = picture(&s, &mut font, Some(&real), &own, mid);
            let mut f = std::fs::File::create(format!("{out}/{n:04}.ppm"))?;
            writeln!(f, "P6 {} {} 255", VIEW.0, VIEW.1)?;
            f.write_all(&px)?;
            n += 1;
        }
        frame += 1;
        if want.as_ref().is_some_and(|w| n >= w.len()) {
            break;
        }
    }
    println!("{n} pictures; {:.1} ms a frame, at most {:.0} ms", spent / frame as f64 * 1000.0, worst * 1000.0);
    Ok(())
}
