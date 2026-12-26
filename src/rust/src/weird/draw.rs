//! Drawing on a grid of cells. Pure functions, with the names of draw.py.
use crate::grid::{cell, len, round, Colour, Grid, Loose};
pub use crate::grid::{head, hex};
use crate::morph::{glyph, SCRAMBLE};
pub use crate::morph::{hash, GLYPHS};

pub const RED: Colour = hex("#d0342c");
pub const ORANGE: Colour = hex("#e8823a");
pub const YELLOW: Colour = hex("#fce94f");
pub const GREEN: Colour = hex("#7dffa0");
pub const CYAN: Colour = hex("#34e2e2");
pub const BLUE: Colour = hex("#4f7fe0");
pub const WHITE: Colour = hex("#eeeeec");
pub const GREY: Colour = hex("#8a909c");
pub const DIM: Colour = hex("#5c6370");

/// `a` at f=0 .. `b` at f=1.
pub fn mix(a: Colour, b: Colour, f: f64) -> Colour {
    let f = f.clamp(0.0, 1.0);
    let (a, b) = (a.channels(), b.channels());
    let [r, g, b] = std::array::from_fn(|i| round(a[i] as f64 + (b[i] - a[i]) as f64 * f) as u32);
    Colour::rgb(r, g, b)
}

pub fn luminance(c: Colour) -> f64 {
    let [r, g, b] = c.channels().map(|v| v as f64 / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Write `text`; spaces leave what is there.
pub fn put(g: &mut Grid, row: i32, col: i32, text: &str, colour: Colour) {
    for (c, ch) in (col..).zip(text.chars()) {
        if ch != ' ' {
            g.set((row, c), ch, colour);
        }
    }
}

/// Write `text`; spaces clear what is there.
pub fn put_solid(g: &mut Grid, row: i32, col: i32, text: &str, colour: Colour) {
    for (c, ch) in (col..).zip(text.chars()) {
        if ch != ' ' {
            g.set((row, c), ch, colour);
        } else {
            g.remove((row, c));
        }
    }
}

pub fn art<S: AsRef<str>>(g: &mut Grid, row: i32, col: i32, lines: &[S], colour: Colour) {
    for (r, line) in (row..).zip(lines) {
        put(g, r, col, line.as_ref(), colour);
    }
}

pub fn art_solid<S: AsRef<str>>(g: &mut Grid, row: i32, col: i32, lines: &[S], colour: Colour) {
    for (r, line) in (row..).zip(lines) {
        put_solid(g, r, col, line.as_ref(), colour);
    }
}

/// The same between the cells, for what moves; what lies under it stays.
pub fn float<S: AsRef<str>>(out: &mut Vec<Loose>, row: f64, col: f64, lines: &[S], colour: Colour) {
    for (r, line) in lines.iter().enumerate() {
        for (c, ch) in line.as_ref().chars().enumerate().filter(|x| x.1 != ' ') {
            out.push(Loose { row: row + r as f64, col: col + c as f64, v: cell(ch, colour) });
        }
    }
}

/// The same, over an empty box.
pub fn float_solid<S: AsRef<str>>(g: &mut Grid, out: &mut Vec<Loose>, row: f64, col: f64, lines: &[S], colour: Colour) {
    let (w, h) = size(lines);
    let past = |at: f64, n: i32| (at + n as f64).ceil() as i32 - at.floor() as i32;
    clear(g, row.floor() as i32, col.floor() as i32, past(row, h), past(col, w));
    float(out, row, col, lines, colour);
}

/// Every character so many (rows, columns) from its cell; one that does not move stays in it.
pub fn moved(mut g: Grid, out: &mut Vec<Loose>, way: impl Fn(i32, i32) -> (f64, f64)) -> Grid {
    g.retain(|(r, c), v| {
        let (dr, dc) = way(r, c);
        if (dr, dc) != (0.0, 0.0) {
            out.push(Loose { row: r as f64 + dr, col: c as f64 + dc, v });
        }
        (dr, dc) == (0.0, 0.0)
    });
    g
}

/// (width, height) of some lines.
pub fn size<S: AsRef<str>>(lines: &[S]) -> (i32, i32) {
    (lines.iter().map(|l| len(l.as_ref())).max().unwrap_or(0), lines.len() as i32)
}

pub fn clear(g: &mut Grid, row: i32, col: i32, h: i32, w: i32) {
    for r in row..row + h {
        for c in col..col + w {
            g.remove((r, c));
        }
    }
}

pub fn tint(mut g: Grid, colour: Colour, f: f64) -> Grid {
    g.for_each_mut(|_, v| v.colour = mix(v.colour, colour, f));
    g
}

/// (row0, col0, row1, col1) of the filled cells, the last two exclusive.
pub fn bounds(g: &Grid) -> (i32, i32, i32, i32) {
    let mut it = g.iter().map(|(p, _)| p);
    let Some((r, c)) = it.next() else { return (0, 0, 0, 0) };
    it.fold((r, c, r + 1, c + 1), |b, (r, c)| (b.0.min(r), b.1.min(c), b.2.max(r + 1), b.3.max(c + 1)))
}

/// 0 at both ends, 1 in between; 0.8 s for each edge.
pub fn fade(t: f64, length: f64) -> f64 {
    fade_edge(t, length, 0.8)
}

pub fn fade_edge(t: f64, length: f64, edge: f64) -> f64 {
    let edge = edge.min(length / 2.0);
    if edge <= 0.0 {
        return 1.0;
    }
    (t / edge).min((length - t) / edge).clamp(0.0, 1.0)
}

/// Text that scrambles in, stays, and scrambles away again, like the wallpaper's own morph.
#[allow(clippy::too_many_arguments)]
pub fn dissolve(g: &mut Grid, row: i32, col: i32, text: &str, colour: Colour, t: f64, length: f64, seed: i32) {
    dissolve_edge(g, row, col, text, colour, t, length, seed, 0.9);
}

#[allow(clippy::too_many_arguments)]
pub fn dissolve_edge(
    g: &mut Grid, row: i32, col: i32, text: &str, colour: Colour, t: f64, length: f64, seed: i32, edge: f64,
) {
    for (i, ch) in (0..).zip(text.chars()) {
        if ch == ' ' {
            continue;
        }
        let d = (hash(row, i, 0, seed) % 1000) as f64 / 1000.0 * edge * 0.7;
        if t < d || t > length - d {
            continue;
        }
        if t < d + edge * 0.3 || t > length - d - edge * 0.3 {
            g.set((row, col + i), glyph(hash(row, col + i, (t * 15.0) as i32, seed)), SCRAMBLE);
        } else {
            g.set((row, col + i), ch, colour);
        }
    }
}

pub fn wrap(text: &str, width: i32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if len(line) + 1 + len(word) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// `text` padded with `fill` to `width` cells, as Python's ljust.
pub fn ljust(text: &str, width: i32, fill: char) -> String {
    let pad = (width - len(text)).max(0) as usize;
    text.chars().chain(std::iter::repeat_n(fill, pad)).collect()
}

/// The lines in a frame, with a title in its top edge unless that is empty.
pub fn boxed<S: AsRef<str>>(lines: &[S], title: &str) -> Vec<String> {
    let w = size(lines).0.max(len(title) + 2);
    let title = if title.is_empty() { String::new() } else { format!(" {title} ") };
    let mut out = vec![ljust(&format!("┌─{title}"), w + 3, '─') + "┐"];
    out.extend(lines.iter().map(|l| format!("│ {} │", ljust(l.as_ref(), w, ' '))));
    out.push(format!("└{}┘", "─".repeat(w as usize + 2)));
    out
}

/// A line of `ch` from `from` to `to`, both (row, col).
pub fn line(g: &mut Grid, from: (f64, f64), to: (f64, f64), ch: char, colour: Colour) {
    let (dr, dc) = (to.0 - from.0, to.1 - from.1);
    let n = ((dr.abs() * 2.0).max(dc.abs()) as i32).max(1);
    for i in 0..=n {
        let (i, n) = (i as f64, n as f64);
        g.set((round(from.0 + dr * i / n), round(from.1 + dc * i / n)), ch, colour);
    }
}

/// An ellipse around `centre` (row, col) with the radii `r` (rows, columns).
pub fn ellipse(g: &mut Grid, centre: (f64, f64), r: (f64, f64), ch: char, colour: Colour) {
    ellipse_step(g, centre, r, ch, colour, 1.0);
}

/// The same with a dot every `step` cells.
pub fn ellipse_step(g: &mut Grid, centre: (f64, f64), r: (f64, f64), ch: char, colour: Colour, step: f64) {
    let around = std::f64::consts::TAU;
    let n = ((around * r.1.max(r.0 * 2.0) / step) as i32).max(8);
    for i in 0..n {
        let a = around * i as f64 / n as f64;
        g.set((round(centre.0 + r.0 * a.sin()), round(centre.1 + r.1 * a.cos())), ch, colour);
    }
}

// 5x5 capitals for title cards; a missing letter is drawn as a blank
#[rustfmt::skip]
fn letter(ch: char) -> [&'static str; 5] {
    match ch {
        'A' => [" ### ", "#   #", "#####", "#   #", "#   #"],
        'B' => ["#### ", "#   #", "#### ", "#   #", "#### "],
        'C' => [" ####", "#    ", "#    ", "#    ", " ####"],
        'D' => ["#### ", "#   #", "#   #", "#   #", "#### "],
        'E' => ["#####", "#    ", "#### ", "#    ", "#####"],
        'F' => ["#####", "#    ", "#### ", "#    ", "#    "],
        'G' => [" ####", "#    ", "#  ##", "#   #", " ####"],
        'H' => ["#   #", "#   #", "#####", "#   #", "#   #"],
        'I' => ["###", " # ", " # ", " # ", "###"],
        'J' => ["  ###", "   # ", "   # ", "#  # ", " ##  "],
        'K' => ["#   #", "#  # ", "###  ", "#  # ", "#   #"],
        'L' => ["#    ", "#    ", "#    ", "#    ", "#####"],
        'M' => ["#   #", "## ##", "# # #", "#   #", "#   #"],
        'N' => ["#   #", "##  #", "# # #", "#  ##", "#   #"],
        'O' => [" ### ", "#   #", "#   #", "#   #", " ### "],
        'P' => ["#### ", "#   #", "#### ", "#    ", "#    "],
        'Q' => [" ### ", "#   #", "# # #", "#  # ", " ## #"],
        'R' => ["#### ", "#   #", "#### ", "#  # ", "#   #"],
        'S' => [" ####", "#    ", " ### ", "    #", "#### "],
        'T' => ["#####", "  #  ", "  #  ", "  #  ", "  #  "],
        'U' => ["#   #", "#   #", "#   #", "#   #", " ### "],
        'V' => ["#   #", "#   #", "#   #", " # # ", "  #  "],
        'W' => ["#   #", "#   #", "# # #", "## ##", "#   #"],
        'X' => ["#   #", " # # ", "  #  ", " # # ", "#   #"],
        'Y' => ["#   #", " # # ", "  #  ", "  #  ", "  #  "],
        'Z' => ["#####", "   # ", "  #  ", " #   ", "#####"],
        '0' => [" ### ", "#  ##", "# # #", "##  #", " ### "],
        '1' => [" # ", "## ", " # ", " # ", "###"],
        '2' => ["#### ", "    #", " ### ", "#    ", "#####"],
        '3' => ["#### ", "    #", " ### ", "    #", "#### "],
        '4' => ["#   #", "#   #", "#####", "    #", "    #"],
        '5' => ["#####", "#    ", "#### ", "    #", "#### "],
        '6' => [" ### ", "#    ", "#### ", "#   #", " ### "],
        '7' => ["#####", "   # ", "  #  ", " #   ", "#    "],
        '8' => [" ### ", "#   #", " ### ", "#   #", " ### "],
        '9' => [" ### ", "#   #", " ####", "    #", " ### "],
        'Ü' => ["#   #", "     ", "#   #", "#   #", " ### "],
        'Ö' => ["#   #", " ### ", "#   #", "#   #", " ### "],
        'Ä' => ["#   #", " ### ", "#   #", "#####", "#   #"],
        ':' => [" ", "#", " ", "#", " "],
        '!' => ["#", "#", "#", " ", "#"],
        '?' => ["### ", "   #", " ## ", "    ", " #  "],
        '.' => [" ", " ", " ", " ", "#"],
        '\'' => ["#", "#", " ", " ", " "],
        '-' => ["   ", "   ", "###", "   ", "   "],
        _ => ["   "; 5],
    }
}

/// `text` in five-row block capitals.
pub fn big(text: &str) -> Vec<String> {
    big_ink(text, '█')
}

pub fn big_ink(text: &str, ink: char) -> Vec<String> {
    let upper: Vec<char> = text.to_uppercase().chars().collect();
    let row = |r: usize| {
        let all: String = upper.iter().map(|ch| letter(*ch)[r].to_string() + "  ").collect();
        all.trim_end().replace('#', ink.encode_utf8(&mut [0; 4]))
    };
    (0..5).map(row).collect()
}

/// Block capitals if they fit, else the plain text.
pub fn fit_big(text: &str, width: i32) -> Vec<String> {
    let lines = big(text);
    if size(&lines).0 <= width {
        return lines;
    }
    wrap(text, width.max(1))
}
