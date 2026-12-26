//! Glyph pictures, made from the font file the way Tk's (Xft and FreeType) are: the same cell
//! size, the same hinting, the same grey levels. fontconfig is asked once, with `fc-match`, which
//! file and which hinting a family means on this PC.
use std::collections::HashMap;
use std::process::Command;

use ab_glyph_rasterizer::{point, Point, Rasterizer};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, Engine, HintingInstance, HintingOptions, OutlinePen, SmoothMode, Target};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

type Error = Box<dyn std::error::Error>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hinting {
    None,
    Light, // fontconfig's "slight", the usual one
    Full,
}

struct Face {
    data: Vec<u8>,
    index: u32,
    hinting: Hinting,
    auto: bool,
    grey: bool, // antialiased
}

impl Face {
    /// What fontconfig answers for `pattern`.
    fn find(pattern: &str) -> Result<Face, Error> {
        const ASK: &str = "%{file}\\n%{index}\\n%{hinting}\\n%{hintstyle}\\n%{autohint}\\n%{antialias}\\n";
        let out = Command::new("fc-match").args(["-f", ASK, pattern]).output();
        let text = out.map_err(|e| format!("cannot run fc-match ({e}); is fontconfig installed?"))?.stdout;
        let text = String::from_utf8_lossy(&text).into_owned();
        let field: Vec<&str> = text.split('\n').collect();
        let [file, index, hinting, style, auto, grey, ..] = field[..] else { return Err("no font found".into()) };
        let data = std::fs::read(file).map_err(|e| format!("cannot read the font {file}: {e}"))?;
        let index = index.parse::<u32>().unwrap_or(0) & 0xffff; // above that: a named instance
        FontRef::from_index(&data, index).map_err(|e| format!("cannot use the font {file}: {e}"))?;
        let hinting = match style {
            _ if hinting == "False" => Hinting::None,
            "0" => Hinting::None,
            "1" => Hinting::Light,
            _ => Hinting::Full,
        };
        Ok(Face { data, index, hinting, auto: auto == "True", grey: grey != "False" })
    }

    fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(&self.data, self.index).ok()
    }

    /// Draw a glyph at `px` pixels per em into `pen`; the advance the hinter gives, if it does.
    fn draw(&self, font: &FontRef, glyph: GlyphId, px: f32, pen: &mut Outline) -> Option<f32> {
        let outlines = font.outline_glyphs();
        let outline = outlines.get(glyph)?;
        let size = Size::new(px);
        let options = |engine, mode| HintingOptions { engine, target: Target::from(mode) };
        let options = match self.hinting {
            Hinting::None => None,
            Hinting::Light => Some(options(Engine::Auto(None), SmoothMode::Light)),
            Hinting::Full if self.auto => Some(options(Engine::Auto(None), SmoothMode::Normal)),
            Hinting::Full => Some(options(Engine::AutoFallback, SmoothMode::Normal)),
        };
        let hinter = options.and_then(|o| HintingInstance::new(&outlines, size, LocationRef::default(), o).ok());
        if let Some(hinter) = hinter {
            if let Ok(m) = outline.draw(DrawSettings::hinted(&hinter, false), pen) {
                return m.advance_width;
            }
            pen.0.clear();
        }
        outline.draw(DrawSettings::unhinted(size, LocationRef::default()), pen).ok()?;
        None
    }
}

/// An outline as straight and curved pieces, y upwards.
#[derive(Default)]
struct Outline(Vec<Piece>);

enum Piece {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

impl OutlinePen for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Piece::Move(point(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Piece::Line(point(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.push(Piece::Quad(point(a, b), point(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.push(Piece::Cubic(point(a, b), point(c, d), point(x, y)));
    }
    fn close(&mut self) {
        self.0.push(Piece::Close);
    }
}

/// A glyph's grey levels, cut to its cell. `x` and `y`: where it starts in the cell.
#[derive(Clone, Default, Debug)]
pub struct Bitmap {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub levels: Vec<u8>,
}

impl Bitmap {
    /// The same a part of a pixel to the right and down, `fx` and `fy` from 0 up to 1.
    pub fn shifted(&self, fx: f64, fy: f64) -> Bitmap {
        let at = |x: i32, y: i32| {
            let inside = (0..self.width).contains(&x) && (0..self.height).contains(&y);
            if inside { self.levels[(y * self.width + x) as usize] as f64 } else { 0.0 }
        };
        let (width, height) = (self.width + 1, self.height + 1);
        let row = |x, y| at(x, y) * (1.0 - fx) + at(x - 1, y) * fx;
        let level = |x, y| (row(x, y) * (1.0 - fy) + row(x, y - 1) * fy).round() as u8;
        let levels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| level(x, y)).collect();
        Bitmap { width, height, levels, ..*self }
    }
}

impl Outline {
    /// Exact area coverage, as FreeType's smooth rasteriser gives, cut to a cell of `cw` x `ch`
    /// pixels whose base line is `ascent` below its top.
    fn fill(&self, cw: i32, ch: i32, ascent: i32, grey: bool) -> Bitmap {
        let mut lo = point(f32::MAX, f32::MAX);
        let mut hi = point(f32::MIN, f32::MIN);
        let mut see = |p: &Point| {
            (lo.x, lo.y) = (lo.x.min(p.x), lo.y.min(p.y));
            (hi.x, hi.y) = (hi.x.max(p.x), hi.y.max(p.y));
        };
        for piece in &self.0 {
            match piece {
                Piece::Move(a) | Piece::Line(a) => see(a),
                Piece::Quad(a, b) => [a, b].into_iter().for_each(&mut see),
                Piece::Cubic(a, b, c) => [a, b, c].into_iter().for_each(&mut see),
                Piece::Close => {}
            }
        }
        if lo.x >= hi.x || lo.y >= hi.y || hi.x - lo.x > 4096.0 || hi.y - lo.y > 4096.0 {
            return Bitmap::default(); // no ink
        }
        let (left, top) = (lo.x.floor(), hi.y.ceil());
        let (w, h) = ((hi.x.ceil() - left) as usize, (top - lo.y.floor()) as usize);
        let at = |p: &Point| point(p.x - left, top - p.y);
        let mut ink = Rasterizer::new(w, h);
        let (mut start, mut pen) = (point(0.0, 0.0), point(0.0, 0.0));
        for piece in &self.0 {
            match piece {
                Piece::Move(a) => (start, pen) = (at(a), at(a)),
                Piece::Line(a) => {
                    ink.draw_line(pen, at(a));
                    pen = at(a);
                }
                Piece::Quad(a, b) => {
                    ink.draw_quad(pen, at(a), at(b));
                    pen = at(b);
                }
                Piece::Cubic(a, b, c) => {
                    ink.draw_cubic(pen, at(a), at(b), at(c));
                    pen = at(c);
                }
                Piece::Close => {
                    ink.draw_line(pen, start);
                    pen = start;
                }
            }
        }
        let (left, top) = (left as i32, ascent - top as i32); // now in the cell
        let (x0, y0) = (left.max(0), top.max(0));
        let (x1, y1) = ((left + w as i32).min(cw), (top + h as i32).min(ch));
        if x0 >= x1 || y0 >= y1 {
            return Bitmap::default();
        }
        let mut out = Bitmap { x: x0, y: y0, width: x1 - x0, height: y1 - y0, levels: vec![] };
        out.levels = vec![0; (out.width * out.height) as usize];
        ink.for_each_pixel_2d(|x, y, v| {
            let (x, y) = (x as i32 + left - x0, y as i32 + top - y0);
            if (0..out.width).contains(&x) && (0..out.height).contains(&y) {
                let level = if grey { (v * 256.0).min(255.0) } else if v >= 0.5 { 255.0 } else { 0.0 };
                out.levels[(y * out.width + x) as usize] = level as u8;
            }
        });
        out
    }
}

/// A font family at one size: the cell and the glyphs in it.
pub struct Font {
    family: String,
    face: Face,
    others: Vec<Face>,                    // fonts for characters the first one lacks, each once
    lacking: HashMap<char, Option<usize>>, // which of them has the character
    px: f32,
    pub cw: i32,
    pub ch: i32,
    pub ascent: i32,
}

/// `size` points in pixels, in FreeType's 64ths.
fn pixels(size: i32, dpi: f64) -> f32 {
    ((size as f64 * dpi / 72.0 * 64.0).floor() / 64.0) as f32
}

fn escaped(family: &str) -> String {
    family.chars().flat_map(|c| "\\-:,".contains(c).then_some('\\').into_iter().chain([c])).collect()
}

/// (width, height, ascent) of a cell, as Tk's `measure("M")` and `metrics("linespace")`.
fn measure(face: &Face, px: f32) -> Option<(i32, i32, i32)> {
    let font = face.font()?;
    let m = font.charmap().map('M')?;
    let upem = font.head().ok()?.units_per_em() as f64;
    let scaled = |v: f64| v * px as f64 / upem;
    let linear = scaled(font.hmtx().ok()?.advance(m)? as f64) as f32;
    let hinted = match face.hinting {
        Hinting::Full => face.draw(&font, m, px, &mut Outline::default()),
        _ => None, // neither changes a glyph's width
    };
    // FreeType rounds both up, on its 64ths
    let up = |v: f64| ((scaled(v) * 64.0).round() / 64.0).ceil() as i32;
    let hhea = font.hhea().ok()?;
    let (mut top, mut bottom) = (hhea.ascender().to_i16(), hhea.descender().to_i16());
    if let (0, 0, Ok(os2)) = (top, bottom, font.os2()) {
        (top, bottom) = (os2.s_typo_ascender(), os2.s_typo_descender());
    }
    let ascent = up(top as f64);
    let width = hinted.unwrap_or(linear).round() as i32;
    Some((width.max(1), (ascent + up(-(bottom as f64))).max(1), ascent))
}

impl Font {
    /// `size` in points, or None: then `fit` chooses one, given what a size measures.
    pub fn new(
        family: &str, size: Option<i32>, dpi: f64, fit: impl FnOnce(&mut dyn FnMut(i32) -> (i32, i32)) -> i32,
    ) -> Result<Font, Error> {
        let find = |size: i32| Face::find(&format!("{}:size={size}:dpi={dpi:.4}", escaped(family)));
        let size = match size {
            Some(size) => size,
            None => {
                let face = find(12)?;
                fit(&mut |size| measure(&face, pixels(size, dpi)).map_or((1, 1), |m| (m.0, m.1)))
            }
        };
        // asked for this very size: fontconfig may leave small ones unhinted
        let face = find(size)?;
        let px = pixels(size, dpi);
        let (cw, ch, ascent) = measure(&face, px).ok_or("the font has no letters")?;
        Ok(Font { family: family.into(), face, others: vec![], lacking: HashMap::new(), px, cw, ch, ascent })
    }

    /// How the pupil of `(o)` moves, in pixels: from its place in the text to the middle of the
    /// eye, and from there how far to each side and up and down without touching the brackets.
    pub fn speck(&mut self) -> ((f64, f64), (f64, f64)) {
        let [l, o, r] = ['(', 'o', ')'].map(|c| self.glyph(c));
        let (cw, ch) = (self.cw as f64, self.ch as f64);
        let mid = |b: &Bitmap| b.y as f64 + b.height as f64 / 2.0;
        let up = mid(&l) - mid(&o);
        // the brackets' ink beside the pupil
        let rows = (o.y as f64 + up) as i32..(o.y as f64 + up) as i32 + o.height;
        let ink = |b: &Bitmap| {
            let (b, rows) = (b.clone(), rows.clone());
            (0..b.levels.len() as i32)
                .filter(move |i| b.levels[*i as usize] > 60 && rows.contains(&(b.y + i / b.width)))
                .map(move |i| b.x + i % b.width)
                .collect::<Vec<i32>>()
        };
        let (Some(a), Some(b)) = (ink(&l).into_iter().max(), ink(&r).into_iter().min()) else {
            return ((0.0, 0.0), (0.35 * cw, 0.2 * ch)); // a font without them
        };
        let (a, b) = ((a + 1) as f64 - cw, b as f64 + cw);
        let side = (a + b) / 2.0 - (o.x as f64 + o.width as f64 / 2.0);
        let reach = (((b - a - o.width as f64) / 2.0 - 0.75).max(0.1 * cw), ((l.height - o.height) as f64 / 2.0).max(0.1 * ch));
        ((side, up), reach)
    }

    /// The picture of a character; an empty one if no font on this PC has it.
    pub fn glyph(&mut self, ch: char) -> Bitmap {
        let has = |face: &Face| face.font().and_then(|f| f.charmap().map(ch)).filter(|g| g.to_u32() != 0);
        let mut face = &self.face;
        if has(face).is_none() {
            let (family, others) = (&self.family, &mut self.others);
            // a font already loaded is asked first: a file can be 20 MB, and there are many characters
            let which = *self.lacking.entry(ch).or_insert_with(|| {
                others.iter().position(|f| has(f).is_some()).or_else(|| {
                    let found = Face::find(&format!("{}:charset={:x}", escaped(family), ch as u32)).ok()?;
                    has(&found)?; // the best match may lack it too
                    others.push(found);
                    Some(others.len() - 1)
                })
            });
            match which {
                Some(i) => face = &self.others[i],
                None => return Bitmap::default(),
            }
        }
        let (Some(font), Some(glyph)) = (face.font(), has(face)) else { return Bitmap::default() };
        let mut outline = Outline::default();
        face.draw(&font, glyph, self.px, &mut outline);
        outline.fill(self.cw, self.ch, self.ascent, face.grey)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells Tk 8.6.12 gives for DejaVu Sans Mono in the container, at 1440 pixels on 366 mm:
    /// (points, measure("M"), linespace, ascent).
    const TK: [(i32, i32, i32, i32); 17] = [
        (6, 5, 10, 8), (7, 6, 12, 9), (8, 7, 14, 11), (9, 8, 15, 12), (10, 8, 17, 13), (11, 9, 19, 15),
        (12, 10, 20, 16), (13, 11, 22, 17), (14, 12, 24, 19), (15, 13, 25, 20), (16, 13, 27, 21), (17, 14, 28, 22),
        (18, 15, 30, 24), (19, 16, 32, 25), (20, 17, 33, 26), (36, 30, 59, 47), (48, 40, 78, 62),
    ];

    #[test]
    fn cells_are_the_size_tk_gives() {
        let face = Face::find("DejaVu Sans Mono:size=12").unwrap();
        for (size, w, h, a) in TK {
            assert_eq!(measure(&face, pixels(size, 1440.0 * 25.4 / 366.0)), Some((w, h, a)), "{size} pt");
        }
    }

    #[test]
    fn a_second_font_is_loaded_once_for_all_its_characters() {
        // DejaVu Sans has these and DejaVu Sans Mono has not
        let mut f = Font::new("DejaVu Sans Mono", Some(15), 96.0, |_| 0).unwrap();
        let lacking: Vec<char> = ('\u{2800}'..'\u{28ff}').chain('\u{1d538}'..'\u{1d56b}').filter(|c| {
            f.face.font().unwrap().charmap().map(*c).is_none()
        }).collect();
        assert!(lacking.len() >= 50);
        let inked = lacking.iter().filter(|c| !f.glyph(**c).levels.is_empty()).count();
        assert!(inked >= 50, "{inked}");
        assert!(f.others.len() <= 3, "{} fonts for {} characters", f.others.len(), lacking.len());
    }

    #[test]
    fn a_pupil_moves_between_its_brackets() {
        for size in [8, 10, 12, 15, 20, 30] {
            let mut f = Font::new("DejaVu Sans Mono", Some(size), 96.0, |_| 0).unwrap();
            let ((x, y), (rx, ry)) = f.speck();
            let (o, l) = (f.glyph('o'), f.glyph('('));
            assert!(x.abs() < 1.5 && rx > 0.15 * f.cw as f64 && rx < 0.8 * f.cw as f64, "{size}: {x} {rx}");
            assert!(ry > 0.05 * f.ch as f64, "{size}: {y} {ry}");
            // it stays as high as the brackets
            let (top, bottom) = (o.y as f64 + y - ry, (o.y + o.height) as f64 + y + ry);
            assert!(top > l.y as f64 - 1.0 && bottom < (l.y + l.height) as f64 + 1.0, "{size}");
        }
        let b = Bitmap { x: 2, y: 3, width: 1, height: 1, levels: vec![200] };
        let half = b.shifted(0.5, 0.0);
        assert_eq!((half.x, half.width, half.height, half.levels), (2, 2, 2, vec![100, 100, 0, 0]));
        assert_eq!(b.shifted(0.0, 0.25).levels, [150, 0, 50, 0]);
    }

    #[test]
    fn glyphs_have_ink_inside_the_cell() {
        let mut f = Font::new("DejaVu Sans Mono", Some(15), 96.0, |_| 0).unwrap();
        for ch in "Mg@█░●ʞƷ┊".chars() {
            let b = f.glyph(ch);
            assert!(b.levels.iter().any(|v| *v > 60), "{ch}");
            assert!(b.x >= 0 && b.x + b.width <= f.cw && b.y >= 0 && b.y + b.height <= f.ch, "{ch}");
        }
        let full = f.glyph('█');
        assert_eq!((full.width, full.height), (f.cw, f.ch));
        assert!(f.glyph(' ').levels.is_empty());
    }
}
