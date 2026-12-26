//! The morph engine: a grid of character cells that scrambles from what it shows to a new target.
//!
//! A cell that changes shows its old character, then random glyphs for `window` seconds, then the
//! new character. Unchanged cells never flicker. Time is always passed in, so this is tested
//! without a clock. `animating(now)` tells the renderer when nothing moves.
use std::collections::BTreeMap;

pub use crate::grid::{cell, Cell, Colour, Grid, Pos};
use crate::grid::hex;

pub const GLYPHS: &[u8] = b"!<>-_\\/[]{}=+*^?#%&$@~01";
pub const SCRAMBLE: Colour = hex("#7dffa0");

#[derive(Clone, Copy, Debug)]
struct Change {
    old: Option<Cell>,
    new: Option<Cell>,
    settle: f64, // the new character shows from here on
    window: f64, // it scrambles for this long before `settle`
}

/// The same scatter of numbers as Python's `_hash`: the low 32 bits of its big integers.
pub fn hash(r: i32, c: i32, k: i32, seed: i32) -> u32 {
    let h = (seed as u32).wrapping_mul(2654435761)
        ^ (r as u32).wrapping_mul(73856093)
        ^ (c as u32).wrapping_mul(19349663)
        ^ (k as u32).wrapping_mul(83492791);
    h ^ h >> 15
}

pub fn glyph(h: u32) -> char {
    GLYPHS[h as usize % GLYPHS.len()] as char
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// A sweep left to right, top to bottom, over the area that changes.
    View,
    /// Each changed cell after a short random delay.
    Live,
}

pub struct Morph {
    window: f64,
    row_delay: f64,
    char_delay: f64,
    live_jitter: f64,
    glyph_rate: f64,
    seed: i32,
    live_window: f64,
    shown: Grid,                    // settled cells
    changes: BTreeMap<Pos, Change>, // cells on their way to a new character
    last_end: f64,                  // latest settle time handed out
    busy_until: f64,                // the same, for the changes still in `changes`
    sweep: Option<(f64, i32, i32)>, // the last view sweep: (t, r0, c0)
}

impl Default for Morph {
    fn default() -> Morph {
        Morph {
            window: 0.35,
            row_delay: 0.12,
            char_delay: 0.012,
            live_jitter: 0.1,
            glyph_rate: 18.0,
            seed: 7,
            live_window: 0.25,
            shown: Grid::new(),
            changes: BTreeMap::new(),
            last_end: 0.0,
            busy_until: f64::NEG_INFINITY,
            sweep: None,
        }
    }
}

impl Morph {
    fn current(&self, pos: Pos) -> Option<Cell> {
        self.changes.get(&pos).map_or_else(|| self.shown.get(pos), |ch| ch.new)
    }

    /// When the last view sweep reaches `pos`, or None if it has passed or never started. A live
    /// change that comes during a sweep waits for this, even at a cell the sweep did not change
    /// (a sparkline growing into blank space, a digit widening).
    fn sweep_slot(&self, pos: Pos) -> Option<f64> {
        let (t, r0, c0) = self.sweep?;
        let slot = t + self.window + (pos.0 - r0) as f64 * self.row_delay + (pos.1 - c0) as f64 * self.char_delay;
        (slot > t + self.window).then_some(slot)
    }

    /// Morph towards `grid`. Cells for which `instant` is true change without scrambling in live
    /// mode (bars and sparklines, which move every second). Returns how many cells change.
    pub fn set_target(&mut self, grid: &Grid, now: f64, mode: Mode, instant: impl Fn(Pos) -> bool) -> usize {
        self.settle(now);
        if self.sweep.is_some() && now >= self.last_end {
            self.sweep = None; // that sweep is over
        }
        let mut changed: Vec<Pos> = grid.iter().filter(|&(p, v)| self.current(p) != Some(v)).map(|(p, _)| p).collect();
        changed.extend(self.shown.iter().map(|(p, _)| p).filter(|&p| !grid.contains(p)));
        changed.extend(self.changes.iter().filter(|(p, ch)| ch.new.is_some() && !grid.contains(**p)).map(|(p, _)| *p));
        if changed.is_empty() {
            return 0;
        }
        let r0 = changed.iter().map(|p| p.0).min().unwrap_or(0);
        let c0 = changed.iter().map(|p| p.1).min().unwrap_or(0);
        if mode == Mode::View {
            self.sweep = Some((now, r0, c0));
        }
        for &pos in &changed {
            let (r, c) = pos;
            let new = grid.get(pos);
            let (delay, mut window) = match mode {
                Mode::View => ((r - r0) as f64 * self.row_delay + (c - c0) as f64 * self.char_delay, self.window),
                Mode::Live => {
                    let share = (hash(r, c, 0, self.seed + 1) % 1000) as f64 / 1000.0;
                    (self.live_jitter * share, self.live_window)
                }
            };
            let mut settle = now + window + delay;
            let slot = self.sweep_slot(pos);
            let prior = self.changes.get_mut(&pos); // settle() ran, so it is still under way
            if mode == Mode::Live {
                if let Some(prior) = prior {
                    // a live update never overtakes a change under way (a view sweep): the cell
                    // keeps its place in time and just lands on the newest target
                    prior.new = new;
                    continue;
                }
                match slot {
                    Some(slot) if slot > now => settle = settle.max(slot), // wait for the sweep
                    _ if instant(pos) => {
                        self.shown.put_or_remove(pos, new);
                        continue;
                    }
                    _ => {}
                }
                self.add(pos, Change { old: self.shown.get(pos), new, settle, window });
                continue;
            }
            let old = match prior {
                None => self.shown.get(pos),
                Some(prior) => {
                    settle = settle.max(prior.settle); // a new sweep never makes it earlier
                    if now >= prior.settle - prior.window {
                        window = settle - now; // already scrambling: keep scrambling
                    }
                    prior.old // it still shows its old character or glyphs
                }
            };
            self.add(pos, Change { old, new, settle, window });
        }
        changed.len()
    }

    fn add(&mut self, pos: Pos, ch: Change) {
        self.last_end = self.last_end.max(ch.settle);
        self.busy_until = self.busy_until.max(ch.settle);
        self.changes.insert(pos, ch);
        self.shown.remove(pos);
    }

    fn settle(&mut self, now: f64) {
        let shown = &mut self.shown;
        self.changes.retain(|&pos, ch| {
            if now >= ch.settle {
                if let Some(v) = ch.new {
                    shown.put(pos, v);
                }
            }
            now < ch.settle
        });
    }

    pub fn animating(&self, now: f64) -> bool {
        !self.changes.is_empty() && now < self.busy_until
    }

    /// The next moment after `now` at which some cell looks different: no frame is needed before.
    pub fn next_change(&self, now: f64) -> f64 {
        // a hair late, or rounding could still show the old ones then
        let glyphs = ((now * self.glyph_rate).floor() + 1.0 + 1e-6) / self.glyph_rate;
        let mut next = f64::INFINITY;
        for ch in self.changes.values().filter(|ch| now < ch.settle) {
            let start = ch.settle - ch.window;
            next = next.min(if now < start { start } else { glyphs.min(ch.settle) });
        }
        next
    }

    fn cell_at(&self, pos: Pos, ch: &Change, now: f64) -> Option<Cell> {
        if now >= ch.settle {
            ch.new
        } else if now >= ch.settle - ch.window {
            let k = (now * self.glyph_rate) as i64 as i32;
            Some(cell(glyph(hash(pos.0, pos.1, k, self.seed)), SCRAMBLE))
        } else {
            ch.old
        }
    }

    /// The cells shown at `now`.
    pub fn grid(&mut self, now: f64) -> Grid {
        self.settle(now);
        let mut g = self.shown.clone();
        for (&pos, ch) in &self.changes {
            g.put_or_remove(pos, self.cell_at(pos, ch, now));
        }
        g
    }

    /// Take `grid` as what is on the screen now, nothing under way: the next target scrambles in
    /// from there.
    pub fn show(&mut self, grid: Grid) {
        self.shown = grid;
        self.changes.clear();
        self.busy_until = f64::NEG_INFINITY;
        self.sweep = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weird::draw;

    fn text(s: &str) -> Grid {
        let mut g = Grid::new();
        draw::put(&mut g, 0, 0, s, draw::WHITE);
        g
    }

    #[test]
    fn a_view_sweeps_and_settles() {
        let mut m = Morph::default();
        assert_eq!(m.set_target(&text("abc"), 0.0, Mode::View, |_| false), 3);
        assert!(m.animating(0.36) && !m.animating(0.375));
        assert_eq!(m.grid(0.1).get((0, 0)).unwrap().colour, SCRAMBLE);
        assert_eq!(m.grid(1.0), text("abc"));
        assert_eq!(m.set_target(&text("abc"), 1.0, Mode::View, |_| false), 0);
    }

    #[test]
    fn a_live_change_scrambles_one_cell_and_an_instant_one_none() {
        let mut m = Morph::default();
        m.show(text("abc"));
        m.set_target(&text("abd"), 5.0, Mode::Live, |_| false);
        let g = m.grid(5.2);
        assert_eq!((g.get((0, 0)), g.get((0, 2)).unwrap().colour), (text("a").get((0, 0)), SCRAMBLE));
        assert_eq!(m.grid(5.36), text("abd"));
        m.set_target(&text("ab"), 6.0, Mode::Live, |_| true);
        assert!(!m.animating(6.0));
        assert_eq!(m.grid(6.0), text("ab"));
    }

    #[test]
    fn a_live_change_waits_for_the_sweep() {
        let mut m = Morph::default();
        m.set_target(&text("abcdefghij"), 0.0, Mode::View, |_| false);
        m.set_target(&text("abcdefghiX"), 0.1, Mode::Live, |_| true);
        assert!(m.animating(0.45));
        assert_eq!(m.grid(0.46), text("abcdefghiX"));
    }

    #[test]
    fn nothing_changes_before_next_change() {
        let mut m = Morph::default();
        m.set_target(&text("hello world"), 0.0, Mode::View, |_| false);
        let mut t = 0.0;
        while m.animating(t) {
            let next = m.next_change(t);
            assert!(next > t);
            assert_eq!(m.grid(t + 1e-9), m.grid(next - 1e-7), "{t}");
            t = next;
        }
        assert_eq!(m.grid(t), text("hello world"));
    }
}
