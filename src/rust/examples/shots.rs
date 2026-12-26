//! Pictures of scenes without a window.
//!
//! cargo run --release --example shots -- OUT_DIR scene[,scene] [one|thousand]
//! writes OUT_DIR/<scene>.ppm: the frames at 15, 50 and 85 % of its length, one below the other
//! at half size.
#[path = "../tests/stage/mod.rs"]
mod stage;

use std::io::Write;

use stareback::font::{Bitmap, Font};
use stareback::grid::{round, Cell, Colour, Pos};
use stareback::weird::{swarm, EYES};
use stage::Stage;

const SIZE: (i32, i32) = (3440, 1440);

struct Picture {
    rgb: Vec<u8>,
    bg: Colour,
}

impl Picture {
    fn put(&mut self, font: &mut Font, (row, col): Pos, v: Cell) {
        let b = font.glyph(v.ch);
        self.stamp(&b, (col * font.cw, row * font.ch), v);
    }

    fn stamp(&mut self, b: &Bitmap, (left, top): (i32, i32), v: Cell) {
        let (ink, bg) = (v.colour.channels(), self.bg.channels());
        for (i, level) in (0..).zip(&b.levels) {
            let (x, y) = (left + b.x + i % b.width, top + b.y + i / b.width);
            if (0..SIZE.0).contains(&x) && (0..SIZE.1).contains(&y) {
                let at = ((y * SIZE.0 + x) * 3) as usize;
                for k in 0..3 {
                    self.rgb[at + k] = (bg[k] + (ink[k] - bg[k]) * *level as i32 / 255) as u8;
                }
            }
        }
    }

    /// Every second pixel's square averaged.
    fn half(&self) -> Vec<u8> {
        let w = SIZE.0 as usize;
        let at = |x: usize, y: usize, k: usize| self.rgb[(y * w + x) * 3 + k] as u32;
        let small = (0..SIZE.1 as usize / 2).flat_map(|y| (0..w / 2).map(move |x| (2 * x, 2 * y)));
        let mix = |(x, y), k| (at(x, y, k) + at(x + 1, y, k) + at(x, y + 1, k) + at(x + 1, y + 1, k)) / 4;
        small.flat_map(|p| [0, 1, 2].map(|k| mix(p, k) as u8)).collect()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, names, rest @ ..] = &args[..] else { return Err("usage: shots OUT_DIR scene[,scene] ...".into()) };
    let pick = |all: &[&'static str], or| all.iter().find(|a| rest.iter().any(|r| r == *a)).copied().unwrap_or(or);
    let mut font = Font::new("DejaVu Sans Mono", Some(15), 96.0, |_| 15)?;
    for name in names.split(',') {
        let set = |c: &mut stareback::config::Config| c.eyes = pick(EYES, "one");
        let mut s = Stage::new(SIZE.0, SIZE.1, (font.cw, font.ch), set);
        let i = s.find(name).ok_or_else(|| format!("no scene named {name}"))?;
        let mut sheet = Vec::new();
        s.play(i, [0.15, 0.5, 0.85], |s, shot| {
            let bg = s.engine.cfg.bg;
            let blank = bg.channels().map(|v| v as u8).repeat((SIZE.0 * SIZE.1) as usize);
            let mut p = Picture { rgb: blank, bg };
            for e in s.engine.ctx.swarm.iter().flat_map(|w| &w.eyes) {
                for (pos, v) in e.grid().iter() {
                    p.put(&mut font, pos, v);
                }
                if let Some(((row, col), (gx, gy))) = e.pupil() {
                    let (home, reach) = font.speck();
                    let quarters = |v: f64| round(v * 4.0);
                    let x = quarters((col * font.cw) as f64 + home.0 + gx * reach.0);
                    let y = quarters((row * font.ch) as f64 + home.1 + gy * reach.1);
                    let part = |v: i32| v.rem_euclid(4) as f64 / 4.0;
                    let b = font.glyph(swarm::PUPIL.ch).shifted(part(x), part(y));
                    p.stamp(&b, (x.div_euclid(4), y.div_euclid(4)), swarm::PUPIL);
                }
            }
            for (pos, v) in shot.text.iter().chain(shot.eye.iter()) {
                p.put(&mut font, pos, v);
            }
            sheet.extend(p.half());
        });
        let path = format!("{out}/{name}.ppm");
        let mut file = std::fs::File::create(&path)?;
        writeln!(file, "P6 {} {} 255", SIZE.0 / 2, SIZE.1 / 2 * 3)?;
        file.write_all(&sheet)?;
        println!("{path}");
    }
    Ok(())
}
