//! Colours and the grid of character cells everything is drawn on.
//!
//! In Python a grid is a dict from (row, col) to (character, colour). Here it is a box of cells
//! that grows when somebody writes outside it: copying one is a memcpy, and going through it is
//! always in reading order.
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Colour(pub u32); // 0xRRGGBB

impl Colour {
    pub const fn channels(self) -> [i32; 3] {
        [(self.0 >> 16 & 255) as i32, (self.0 >> 8 & 255) as i32, (self.0 & 255) as i32]
    }

    pub const fn rgb(r: u32, g: u32, b: u32) -> Colour {
        Colour((r & 255) << 16 | (g & 255) << 8 | b & 255)
    }
}

impl fmt::Display for Colour {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

impl fmt::Debug for Colour {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// `hex("#e8c56a")`; in a `const` a wrong one is an error when compiling.
pub const fn hex(s: &str) -> Colour {
    match try_hex(s) {
        Some(c) => c,
        None => panic!("a colour is written #rrggbb"),
    }
}

pub const fn try_hex(s: &str) -> Option<Colour> {
    let b = s.as_bytes();
    if b.len() != 7 || b[0] != b'#' {
        return None;
    }
    let (mut v, mut i) = (0u32, 1);
    while i < 7 {
        let d = match b[i] {
            c @ b'0'..=b'9' => c - b'0',
            c @ b'a'..=b'f' => c - b'a' + 10,
            c @ b'A'..=b'F' => c - b'A' + 10,
            _ => return None,
        };
        v = v << 4 | d as u32;
        i += 1;
    }
    Some(Colour(v))
}

/// A character between the cells: the row and column its cell would start at. In front of all.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Loose {
    pub row: f64,
    pub col: f64,
    pub v: Cell,
}

impl Loose {
    /// The cells it touches; some may come twice.
    pub fn under(&self) -> impl Iterator<Item = Pos> {
        let (rows, cols) = ([self.row.floor(), self.row.ceil()], [self.col.floor(), self.col.ceil()]);
        rows.into_iter().flat_map(move |r| cols.into_iter().map(move |c| (r as i32, c as i32)))
    }
}

pub type Pos = (i32, i32); // (row, col) in screen cells
pub type Area = (i32, i32, i32, i32); // (row, col, height, width) in screen cells

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub ch: char,
    pub colour: Colour,
}

pub const fn cell(ch: char, colour: Colour) -> Cell {
    Cell { ch, colour }
}

// cells written further out than this are dropped: no screen reaches there
const FAR: (i32, i32) = (-1000, 5000);

#[derive(Clone, Default)]
pub struct Grid {
    r0: i32,
    c0: i32,
    h: i32,
    w: i32,
    cells: Vec<Option<Cell>>,
    n: usize,
}

impl Grid {
    pub fn new() -> Grid {
        Grid::default()
    }

    /// An empty grid with room for `h` x `w` cells from (row, col) on, so it need not grow.
    pub fn with_room(row: i32, col: i32, h: i32, w: i32) -> Grid {
        let (h, w) = (h.max(0), w.max(0));
        Grid { r0: row, c0: col, h, w, cells: vec![None; (h * w) as usize], n: 0 }
    }

    fn at(&self, (r, c): Pos) -> Option<usize> {
        let (y, x) = (r.wrapping_sub(self.r0), c.wrapping_sub(self.c0));
        (0 <= y && y < self.h && 0 <= x && x < self.w).then(|| (y * self.w + x) as usize)
    }

    pub fn get(&self, pos: Pos) -> Option<Cell> {
        self.at(pos).and_then(|i| self.cells[i])
    }

    pub fn contains(&self, pos: Pos) -> bool {
        self.get(pos).is_some()
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    pub fn set(&mut self, pos: Pos, ch: char, colour: Colour) {
        self.put(pos, cell(ch, colour));
    }

    pub fn put(&mut self, pos: Pos, v: Cell) {
        let i = match self.at(pos) {
            Some(i) => i,
            None => {
                if pos.0 < FAR.0 || pos.1 < FAR.0 || pos.0 > FAR.1 || pos.1 > FAR.1 {
                    return;
                }
                self.grow(pos);
                match self.at(pos) {
                    Some(i) => i,
                    None => return,
                }
            }
        };
        self.n += self.cells[i].is_none() as usize;
        self.cells[i] = Some(v);
    }

    pub fn put_or_remove(&mut self, pos: Pos, v: Option<Cell>) {
        match v {
            Some(v) => self.put(pos, v),
            None => self.remove(pos),
        }
    }

    pub fn remove(&mut self, pos: Pos) {
        if let Some(i) = self.at(pos) {
            self.n -= self.cells[i].is_some() as usize;
            self.cells[i] = None;
        }
    }

    fn grow(&mut self, (r, c): Pos) {
        // half as much again on the side that was too short, so writing a line stays cheap
        let span = |lo: i32, n: i32, v: i32| {
            if n == 0 {
                return (v, 8);
            }
            let (mut a, mut b) = (lo, lo + n);
            if v < a {
                a = v - n / 2 - 2;
            }
            if v >= b {
                b = v + n / 2 + 2;
            }
            (a, b - a)
        };
        let empty = self.cells.is_empty();
        let ((r0, h), (c0, w)) = if empty {
            (span(r, 0, r), span(c, 0, c))
        } else {
            (span(self.r0, self.h, r), span(self.c0, self.w, c))
        };
        let mut g = Grid::with_room(r0, c0, h, w);
        for y in 0..self.h {
            let from = (y * self.w) as usize;
            let to = ((y + self.r0 - r0) * w + self.c0 - c0) as usize;
            let n = self.w as usize;
            g.cells[to..to + n].copy_from_slice(&self.cells[from..from + n]);
        }
        g.n = self.n;
        *self = g;
    }

    /// Every cell in reading order.
    pub fn iter(&self) -> impl Iterator<Item = (Pos, Cell)> + '_ {
        let (r0, c0, w) = (self.r0, self.c0, self.w.max(1) as usize);
        self.cells.chunks(w).enumerate().flat_map(move |(y, row)| {
            row.iter().enumerate().filter_map(move |(x, v)| v.map(|v| ((r0 + y as i32, c0 + x as i32), v)))
        })
    }

    pub fn retain(&mut self, mut keep: impl FnMut(Pos, Cell) -> bool) {
        for (i, slot) in self.cells.iter_mut().enumerate() {
            if let Some(v) = *slot {
                let i = i as i32;
                if !keep((self.r0 + i / self.w, self.c0 + i % self.w), v) {
                    *slot = None;
                    self.n -= 1;
                }
            }
        }
    }

    /// Change cells in place.
    pub fn for_each_mut(&mut self, mut f: impl FnMut(Pos, &mut Cell)) {
        for (i, slot) in self.cells.iter_mut().enumerate() {
            if let Some(v) = slot {
                let i = i as i32;
                f((self.r0 + i / self.w, self.c0 + i % self.w), v);
            }
        }
    }

    /// The box the grid keeps cells for: (row, col, height, width). Not all of it is filled.
    pub fn room(&self) -> (i32, i32, i32, i32) {
        (self.r0, self.c0, self.h, self.w)
    }

    /// The cells of one row of the room, for the painter.
    pub fn row(&self, r: i32) -> &[Option<Cell>] {
        let y = r - self.r0;
        if y < 0 || y >= self.h {
            return &[];
        }
        &self.cells[(y * self.w) as usize..((y + 1) * self.w) as usize]
    }
}

impl PartialEq for Grid {
    fn eq(&self, other: &Grid) -> bool {
        self.n == other.n
            && if self.room() == other.room() {
                self.cells == other.cells
            } else {
                self.iter().eq(other.iter())
            }
    }
}

impl fmt::Debug for Grid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_map().entries(self.iter().map(|(p, v)| (p, (v.ch, v.colour)))).finish()
    }
}

impl FromIterator<(Pos, Cell)> for Grid {
    fn from_iter<T: IntoIterator<Item = (Pos, Cell)>>(it: T) -> Grid {
        let mut g = Grid::new();
        for (p, v) in it {
            g.put(p, v);
        }
        g
    }
}

/// Python's `round`: a half goes to the even neighbour.
pub fn round(x: f64) -> i32 {
    x.round_ties_even() as i32
}

/// The number of characters, which is the number of cells.
pub fn len(s: &str) -> i32 {
    s.chars().count() as i32
}

/// The first `n` characters (none if `n` is below zero).
pub fn head(s: &str, n: i32) -> &str {
    match s.char_indices().nth(n.max(0) as usize) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_grows_both_ways_and_compares_by_its_cells() {
        let mut g = Grid::new();
        let red = hex("#ff0000");
        for (r, c) in [(5, 5), (-3, 2), (40, 100), (0, 0), (5, 5)] {
            g.set((r, c), 'x', red);
        }
        assert_eq!(g.len(), 4);
        assert_eq!(g.iter().map(|(p, _)| p).collect::<Vec<_>>(), [(-3, 2), (0, 0), (5, 5), (40, 100)]);
        let h: Grid = g.iter().collect();
        assert_eq!(g, h);
        g.remove((0, 0));
        assert!(g != h && g.len() == 3 && !g.contains((0, 0)));
        g.set((1 << 30, 0), 'x', red); // too far: dropped, not a gigabyte
        assert_eq!(g.len(), 3);
        g.retain(|p, _| p.0 > 0);
        assert_eq!(g.len(), 2);
    }

    #[test]
    fn colours_and_rounding() {
        assert_eq!(hex("#0B0e14").to_string(), "#0b0e14");
        assert!(try_hex("#12345").is_none() && try_hex("1234567").is_none());
        assert_eq!([round(0.5), round(1.5), round(-0.5), round(2.51)], [0, 2, 0, 3]);
        assert_eq!((head("äbc", 2), head("ab", 9), head("ab", -1)), ("äb", "ab", ""));
    }
}
