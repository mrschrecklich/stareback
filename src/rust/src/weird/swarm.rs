//! About forty small eyes round the big one, in three sizes. A speck, `(o)`, has a pupil that is
//! placed by pixels; the two bigger sizes are shaded like the big eye, each with a spring, blinks
//! and a pupil of its own. `step` tells which look different now, so the renderer touches only
//! their cells.
use std::f64::consts::TAU;

use crate::cover::{shows, Rect};
use crate::eye::{Events, Eye, EyeShape, Hurt, LID_BASE};
use crate::grid::{cell, hex, round, Cell, Colour, Grid, Loose, Pos};
use crate::rng::Rng;

use super::scene::Area;

pub const REST: f64 = 0.33; // seconds between looks while the cursor rests
pub const DIRECTIONS: i32 = 64; // a speck's
pub const BRACKET: Colour = hex("#5c6370");
pub const PUPIL: Cell = cell('o', hex("#ffc870"));

const BLINK: f64 = 0.25; // seconds a speck's lids stay shut
const LIDS: f64 = 0.12; // seconds they take to shut or open
const WAKING: f64 = 1.6; // the same for an eye that has just come or grown
const ASIDE: f64 = 1.0; // seconds an eye stays away after the last letter in its place
const BETWEEN: f64 = 4.0; // seconds between two changes of `growing`, also when many are due
const STEP: (f64, f64) = (3.0, 12.0); // `random`: seconds from one eye that comes or goes to the next
const STAY: (f64, f64) = (60.0, 420.0); // and how long a number stays once it is reached
const NONE: f64 = 0.12; // how often that number is none at all
const NEAR: f64 = 60.0; // pixels: nearer than this the pupil moves toward the middle
const SHY: f64 = 170.0; // pixels: nearer than this the smallest ones shut
const GAP: (i32, i32) = (2, 4); // free rows or columns between two eyes, and to the content
const EDGE: (i32, i32) = (2, 3); // and to the screen's edge
const MOST_REBELS: f64 = 0.4; // of all; the others go on following the cursor

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Size {
    Speck,
    Drawn,
    Shaded,
}

impl Size {
    /// (rows, columns), all odd: an eye that grows keeps its middle.
    pub const fn cells(self) -> (i32, i32) {
        match self {
            Size::Speck => (1, 3),
            Size::Drawn => (9, 19),
            Size::Shaded => (13, 29),
        }
    }

    /// The box of one with its middle on `pos`.
    pub const fn area(self, pos: Pos) -> Area {
        let (h, w) = self.cells();
        (pos.0 - h / 2, pos.1 - w / 2, h, w)
    }
}

/// How many (specks, drawn, shaded) the room is enough for, given in cells. The bigger ones are
/// the first to go.
pub fn counts(few: bool, room: i32) -> [i32; 3] {
    let full = (room as f64 / 20000.0).min(1.0); // about what 3440x1440 has beside the content
    let shaded = (2.9 * full - 0.9) as i32;
    let drawn = (6.9 * full - 0.6).max(0.0) as i32;
    if few {
        // eight in all, however small the screen
        let (drawn, shaded) = (drawn.min(2), shaded.clamp(0, 1));
        return [8 - drawn - shaded, drawn, shaded];
    }
    [round(32.0 * full).max(8), drawn, shaded.max(0)]
}

/// Free (rows, columns) between two boxes; below zero they overlap that way.
fn between(a: Area, b: Area) -> (i32, i32) {
    ((b.0 - a.0 - a.2).max(a.0 - b.0 - b.2), (b.1 - a.1 - a.3).max(a.1 - b.1 - b.3))
}

/// Places for that many eyes: the biggest first, each the loneliest of some places drawn at
/// random. For a big one that finds no place a speck comes, if there is one for that.
pub fn layout(cols: i32, rows: i32, keep_out: Area, mut counts: [i32; 3], rng: &mut Rng) -> Vec<(Size, Pos)> {
    let mut out: Vec<(Size, Pos)> = Vec::new();
    let mut boxes = vec![keep_out];
    for (size, tries) in [(Size::Shaded, 60), (Size::Drawn, 30), (Size::Speck, 12)] {
        for n in 0..counts[size as usize] {
            let mut free = Vec::new();
            for pos in (0..rows).flat_map(|r| (0..cols).map(move |c| (r, c))) {
                let (r, c, h, w) = size.area(pos);
                let inside = r >= EDGE.0 && c >= EDGE.1 && r + h <= rows - EDGE.0 && c + w <= cols - EDGE.1;
                let clear = |b: &Area| {
                    let (dr, dc) = between((r, c, h, w), *b);
                    dr >= GAP.0 || dc >= GAP.1
                };
                if inside && boxes.iter().all(clear) {
                    free.push(pos);
                }
            }
            if free.is_empty() {
                counts[0] += counts[size as usize] - n;
                break;
            }
            // a row is about as high as two columns are wide; the edge counts half
            let lonely = |pos: Pos| {
                let a = size.area(pos);
                let edge = (4 * a.0).min(4 * (rows - a.0 - a.2)).min(2 * a.1).min(2 * (cols - a.1 - a.3)) as f64;
                let far = |b: &Area| {
                    let (dr, dc) = between(a, *b);
                    (2.0 * dr.max(0) as f64).hypot(dc.max(0) as f64)
                };
                boxes.iter().map(far).fold(edge, f64::min)
            };
            let some: Vec<Pos> = (0..tries).map(|_| *rng.choice(&free)).collect();
            let best = some.into_iter().max_by(|a, b| lonely(*a).total_cmp(&lonely(*b))).unwrap_or(free[0]);
            boxes.push(size.area(best));
            out.push((size, best));
        }
    }
    out
}

/// Where the pupil goes for a gaze of that length, in one of the directions.
pub fn direction((x, y): (f64, f64)) -> (f64, f64) {
    let step = TAU / DIRECTIONS as f64;
    let (a, r) = ((y.atan2(x) / step).round() * step, x.hypot(y));
    (r * a.cos(), r * a.sin())
}

pub struct Small {
    pub pos: Pos,           // its middle
    pub full: Size,         // how big it gets
    pub size: Option<Size>, // how big it is; None: not there yet
    pub rebel: bool,        // looks at you, not at the cursor
    pub out: bool, // to be seen: neither hushed nor where text is
    aside: f64,    // until then text needs its place
    lids: f64,     // 0 shut .. 1 open
    waking: bool,  // they open slowly
    leaves: bool,  // its lids shut for good
    gone: bool,    // `random`: not there for now; it keeps its place and size
    grown: bool,   // just now: its first picture has them shut
    lag: f64,      // seconds it is behind the cursor
    hides: f64,    // the cursor was near: shut until then
    stray: Option<(f64, f64)>, // where a rebel looks, in pixels from its middle; None: at the cursor
    stray_at: f64, // when it looks elsewhere
    hurt: Hurt,
    rng: Rng,
    // a speck
    gaze: (f64, f64),
    shown: Option<(f64, f64)>, // where its pupil was last put; None: shut
    blink_at: f64,
    // a bigger one
    eye: Option<Eye>,
    seen: Option<(f64, f64)>, // the cursor as it sees it
    rests: bool,              // it was drawn at rest
    unseen: bool,             // a window covered it: it has stood still since
}

/// What a step hands to every eye.
struct Moment<'a> {
    now: f64,
    dt: f64,
    pointer: (f64, f64),
    cell: (f64, f64),
    hushed: bool,
    taken: Option<&'a Grid>,
    sync: Option<bool>, // all blink together: whether shut just now
    calm: bool,         // nobody blinks
}

impl Small {
    fn new((full, pos): (Size, Pos), rng: &mut Rng) -> Small {
        let mut own = Rng::new((rng.random() * 1e9) as u64);
        let lag = own.uniform(0.04, 0.12);
        Small {
            pos,
            full,
            size: None,
            rebel: false,
            out: false,
            aside: f64::NEG_INFINITY,
            lids: 1.0,
            waking: false,
            leaves: false,
            gone: false,
            grown: false,
            lag,
            hides: f64::NEG_INFINITY,
            stray: Some((0.0, 0.0)),
            stray_at: f64::NEG_INFINITY,
            hurt: Hurt::default(),
            rng: own,
            gaze: (0.0, 0.0),
            shown: None,
            blink_at: 0.0,
            eye: None,
            seen: None,
            rests: false,
            unseen: false,
        }
    }

    /// The box it fills now.
    pub fn area(&self) -> Area {
        self.size.unwrap_or(Size::Speck).area(self.pos)
    }

    /// Whether a letter between two cells is in its way. There may be a thousand, sixty times a second: only comparisons.
    pub fn touched<'a>(&self, mut loose: impl Iterator<Item = &'a Loose>) -> bool {
        let (r, c, h, w) = self.area();
        let (rows, cols) = ((r as f64 - 1.0, (r + h) as f64), (c as f64 - 2.0, (c + w + 1) as f64));
        loose.any(|l| l.row > rows.0 && l.row < rows.1 && l.col > cols.0 && l.col < cols.1)
    }

    /// Whether there is text in its way: in its box, or right beside it.
    pub fn hit(&self, text: impl Fn(Pos) -> bool) -> bool {
        let (r, c, h, w) = self.area();
        (r..r + h).any(|r| (c - 1..=c + w).any(|c| text((r, c))))
    }

    /// Its cells, without a speck's pupil.
    pub fn grid(&self) -> Grid {
        let (r, c, h, w) = self.area();
        let mut g = Grid::with_room(r, c, h, w);
        match (&self.eye, self.size) {
            _ if !self.out => {}
            (Some(eye), _) => return eye.grid(c, r),
            (None, None) => {}
            (None, Some(_)) => {
                g.set((r, c), '(', BRACKET);
                g.set((r, c + 2), ')', BRACKET);
                if self.shown.is_none() {
                    g.set((r, c + 1), '-', BRACKET);
                }
            }
        }
        g
    }

    /// A speck's pupil: the cell it belongs to, and how far it is from the middle, -1 to 1.
    pub fn pupil(&self) -> Option<(Pos, (f64, f64))> {
        let gaze = self.shown.filter(|_| self.out && self.size == Some(Size::Speck))?;
        Some((self.pos, gaze))
    }

    /// The next size. `at_once`: it is there when the program starts, so nobody sees it grow.
    fn grow(&mut self, now: f64, at_once: bool, look: &Look) {
        let size = if self.size.is_none() { Size::Speck } else { [Size::Drawn, Size::Shaded][(self.size > Some(Size::Speck)) as usize] };
        self.size = Some(size);
        (self.lids, self.waking, self.grown) = (at_once as i32 as f64, !at_once, true);
        (self.shown, self.rests) = (None, false);
        self.blink_at = now + self.rng.uniform(4.0, 60.0);
        if size > Size::Speck {
            let (h, w) = size.cells();
            let mut eye = Eye::new(EyeShape::new(w, h, look.cell.1 / look.cell.0), look.accent, look.bg);
            eye.events = Events::small((self.rng.random() * 1e9) as u64, now);
            self.eye = Some(eye);
        }
    }

    /// There, and not about to go.
    fn stays(&self) -> bool {
        self.size.is_some() && !self.gone && !self.leaves
    }

    /// Come back with the lids shut and open them, or shut them and go.
    fn turn(&mut self, comes: bool) {
        (self.leaves, self.waking) = (!comes, comes);
        self.gone &= !comes;
    }

    /// Somebody clicked on it.
    pub fn click(&mut self, now: f64) {
        self.hurt.click(now);
    }

    /// A rebel looks at you, but nobody looks at one spot for long: from eye to eye, to the mouth,
    /// and now and then at the cursor after all.
    fn strays(&mut self, now: f64) {
        if now < self.stray_at {
            return;
        }
        let glance = self.stray.is_some() && self.rng.random() < 0.14;
        self.stray = (!glance).then(|| {
            let side = if self.stray.is_some_and(|s| s.0 > 0.0) { -1.0 } else { 1.0 };
            (side * self.rng.uniform(70.0, 330.0), self.rng.uniform(-170.0, 230.0))
        });
        self.stray_at = now + if glance { self.rng.uniform(0.5, 0.9) } else { self.rng.uniform(0.7, 2.6) };
    }

    /// It goes, if it is about to and nobody can see it go.
    fn leave(&mut self, unseen: bool) {
        if self.leaves && unseen {
            (self.leaves, self.gone) = (false, true);
        }
    }

    /// Returns when it needs the next step (now: as soon as can be) and whether it looks different.
    fn step(&mut self, m: &Moment) -> (f64, bool) {
        let Some(size) = self.size else { return (f64::INFINITY, false) };
        if m.taken.is_some_and(|g| self.hit(|pos| g.contains(pos))) {
            self.aside = m.now + ASIDE;
        }
        self.leave(self.lids <= 0.0);
        let was = std::mem::replace(&mut self.out, !self.gone && !m.hushed && m.now >= self.aside);
        if !self.out {
            self.lids = 0.0; // it comes back with its eyes shut
            return (f64::INFINITY, was);
        }
        let unseen = std::mem::take(&mut self.unseen);
        let missed = m.calm || !was || unseen;
        if missed && m.now >= self.blink_at {
            self.blink_at = m.now + self.rng.uniform(15.0, 60.0);
        }
        let blinks = size == Size::Speck && m.now >= self.blink_at;
        if blinks && m.now >= self.blink_at + BLINK {
            self.blink_at = m.now + self.rng.uniform(15.0, 60.0);
        }
        if self.rebel {
            self.strays(m.now);
        }
        let (cw, ch) = m.cell;
        let middle = ((self.pos.1 as f64 + 0.5) * cw, (self.pos.0 as f64 + 0.5) * ch);
        let stray = self.stray.filter(|_| self.rebel);
        let way = |p: (f64, f64)| stray.unwrap_or((p.0 - middle.0, p.1 - middle.1));
        // the smallest ones are shy: interested from afar, shut as long as the cursor is near,
        // and then in no hurry, each in its own time
        let near = size == Size::Speck && (m.pointer.0 - middle.0).hypot(m.pointer.1 - middle.1) < SHY;
        if near && was {
            self.hides = m.now + self.lag * 18.0;
        }
        let hides = m.now < self.hides;
        let shut = m.sync.unwrap_or(hides || m.now >= self.blink_at && blinks);
        let lids = if shut || self.leaves { 0.0 } else { self.hurt.lids(m.now) };
        // what changes without the cursor: a rebel's mind, a shy one's, and pain
        let later = [(self.rebel, self.stray_at), (hides && !near, self.hides), (m.now < self.hurt.until(), m.now)];
        let later = later.iter().filter(|l| l.0).fold(f64::INFINITY, |a, l| a.min(l.1));
        let moves = self.lids != lids;
        let still = std::mem::take(&mut self.grown) || !was;
        let far = if still { 0.0 } else { m.dt / if self.waking || self.leaves { WAKING } else { LIDS } };
        self.lids += (lids - self.lids).clamp(-far, far);
        self.waking &= self.lids < 1.0;
        let soon = moves || blinks;

        if let Some(eye) = &mut self.eye {
            let ease = 1.0 - (-m.dt / self.lag).exp();
            let mut p = self.seen.unwrap_or(m.pointer);
            p = (p.0 + (m.pointer.0 - p.0) * ease, p.1 + (m.pointer.1 - p.1) * ease);
            if (p.0 - m.pointer.0).hypot(p.1 - m.pointer.1) < 0.5 {
                p = m.pointer;
            }
            self.seen = Some(p);
            if missed {
                eye.events.postpone(m.now);
            }
            eye.events.stare = self.rebel;
            eye.lid_base = LID_BASE * self.lids;
            let (dx, dy) = way(p);
            eye.step(m.now, dx, dy);
            let busy = eye.busy() || moves;
            let draw = busy || !std::mem::replace(&mut self.rests, !busy);
            let next = if busy || p != m.pointer { m.now } else { eye.next_wake(m.now, 1.0) };
            return (next.min(later), draw || !was || unseen);
        }

        let (dx, dy) = way(m.pointer);
        // a rebel's own way is short: its pupil stays near the middle
        let k = 1.0 / dx.hypot(dy).max(if stray.is_some() { 6.0 * NEAR } else { NEAR });
        let to = (dx * k, dy * k);
        let ease = 1.0 - (-m.dt / self.lag).exp();
        self.gaze = (self.gaze.0 + (to.0 - self.gaze.0) * ease, self.gaze.1 + (to.1 - self.gaze.1) * ease);
        let rests = (self.gaze.0 - to.0).hypot(self.gaze.1 - to.1) < 0.02;
        if rests {
            self.gaze = to;
        }
        let new = (self.lids >= 0.5).then(|| direction(self.gaze));
        let draw = std::mem::replace(&mut self.shown, new) != new;
        (if soon || !rests { m.now } else { self.blink_at.min(later) }, draw || !was || unseen)
    }
}

/// What the bigger ones are drawn with.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub cell: (f64, f64), // width and height in pixels
    pub accent: Colour,
    pub bg: Colour,
}

/// The number of eyes changes at random.
struct Wander {
    rng: Rng,
    goal: Option<usize>, // so many there are to be; None: not drawn yet
    next: f64,           // when the next one comes or goes
}

impl Wander {
    fn draw(&mut self, all: usize) -> usize {
        if self.rng.random() < NONE { 0 } else { self.rng.randint(1, all.max(1) as i32) as usize }
    }
}

pub struct Swarm {
    pub solid: Vec<Rect>, // what windows cover, in pixels
    grows: bool,
    wander: Option<Wander>,
    look: Look,
    pub eyes: Vec<Small>,
    changes: Vec<usize>, // one number of an eye for each size it reaches, in the order of `growing`
    done: usize,         // how many of them have happened
    grown_at: f64,
    last: Option<f64>, // the last step's time
    sync_at: f64,
    sync_until: f64,
    calm_until: f64,
    pub shut: bool, // a scene hushed them
}

impl Swarm {
    pub fn new(mode: &str, (cols, rows): (i32, i32), keep_out: Area, look: Look) -> Swarm {
        let mut rng = Rng::new(5);
        let counts = counts(mode == "few", cols * rows - keep_out.2 * keep_out.3);
        let places = layout(cols, rows, keep_out, counts, &mut rng);
        let mut eyes: Vec<Small> = places.iter().map(|p| Small::new(*p, &mut rng)).collect();
        let mut changes: Vec<usize> = (0..eyes.len()).flat_map(|i| vec![i; eyes[i].full as usize + 1]).collect();
        rng.shuffle(&mut changes);
        // the dissenter: near the content, where it can be noticed
        let middle = (keep_out.0 + keep_out.2 / 2, keep_out.1 + keep_out.3 / 2);
        let mut near: Vec<usize> = (0..eyes.len()).collect();
        near.sort_by(|&a, &b| away(eyes[a].pos, middle).total_cmp(&away(eyes[b].pos, middle)));
        near.truncate(6);
        if !near.is_empty() {
            eyes[*rng.choice(&near)].rebel = true;
        }
        Swarm {
            solid: vec![],
            grows: mode == "growing",
            wander: None,
            look,
            eyes,
            changes,
            done: 0,
            grown_at: f64::NEG_INFINITY,
            last: None,
            sync_at: -10.0,
            sync_until: -1.0,
            calm_until: -1.0,
            shut: false,
        }
    }

    /// From now on eyes come and go at random, beginning with `count` of them, or any number.
    pub fn wander(&mut self, rng: Rng, count: Option<usize>) {
        self.wander = Some(Wander { rng, goal: count, next: f64::NEG_INFINITY });
    }

    /// How many are there and stay for now.
    pub fn here(&self) -> usize {
        self.eyes.iter().filter(|e| e.stays()).count()
    }

    /// True until the first step: nothing of it is on the screen yet, but something of an older
    /// one may be.
    pub fn fresh(&self) -> bool {
        self.last.is_none()
    }

    /// The rival at work: `count` eyes in all look at you, but never so many that nobody follows
    /// the cursor.
    pub fn recruit(&mut self, count: i64) {
        let Some(first) = self.eyes.iter().find(|e| e.rebel).map(|e| e.pos) else { return };
        let most = ((self.eyes.len() as f64 * MOST_REBELS) as i64).max(1);
        let mut near: Vec<usize> = (0..self.eyes.len()).collect();
        near.sort_by(|&a, &b| away(self.eyes[a].pos, first).total_cmp(&away(self.eyes[b].pos, first)));
        for i in near.into_iter().take(count.clamp(1, most) as usize) {
            self.eyes[i].rebel = true;
        }
    }

    /// Whether one of them can be seen beside the windows.
    pub fn seen(&self) -> bool {
        let cell = (self.look.cell.0 as i32, self.look.cell.1 as i32);
        self.eyes.iter().any(|e| e.size.is_none() || shows(Rect::of(e.area(), cell), &self.solid))
    }

    /// How many of the eyes that are there look at you.
    pub fn rebels(&self) -> usize {
        self.eyes.iter().filter(|e| e.rebel && e.stays()).count()
    }

    /// A click at (x, y) pixels: whoever is hit feels it. True if one was.
    pub fn click(&mut self, now: f64, (x, y): (f64, f64)) -> bool {
        let (cw, ch) = self.look.cell;
        let hit = |e: &Small| {
            let (r, c, h, w) = e.area();
            let (dx, dy) = ((c as f64 + w as f64 / 2.0) * cw - x, (r as f64 + h as f64 / 2.0) * ch - y);
            e.out && e.size.is_some() && dx.abs() <= (w as f64 / 2.0 + 1.0) * cw && dy.abs() <= (h as f64 / 2.0 + 0.5) * ch
        };
        let mut any = false;
        for e in self.eyes.iter_mut().filter(|e| hit(e)) {
            e.click(now);
            any = true;
        }
        any
    }

    /// All blink at once three times, a second and a half apart, then none for a while.
    pub fn synchrony(&mut self, now: f64) {
        (self.sync_at, self.sync_until, self.calm_until) = (now, now + 4.5, now + 40.0);
    }

    /// Let come or grow what is due. Never two at once in front of you: after a night in standby
    /// many are due, and they take their turns.
    fn grow(&mut self, now: f64, uptime: f64) {
        let all = self.changes.len();
        // none for ten minutes, then all of them after a day
        let share = ((uptime - 600.0) / 86400.0).clamp(0.0, 1.0).powf(0.7);
        let due = if self.grows { (share * all as f64) as usize } else { all };
        let first = self.fresh();
        while self.done < due && (first || !self.shut && now >= self.grown_at + BETWEEN) {
            self.eyes[self.changes[self.done]].grow(now, first, &self.look);
            self.done += 1;
            if !first {
                self.grown_at = now;
            }
        }
    }

    /// One eye more or less, if it is time: toward the number drawn, and then that one for a while.
    fn come_and_go(&mut self, now: f64) {
        let (first, all, here) = (self.fresh(), self.eyes.len(), self.here());
        let Some(w) = &mut self.wander else { return };
        if first {
            // nobody sees them go
            let goal = w.goal.unwrap_or_else(|| w.draw(all)).min(all);
            let mut order: Vec<usize> = (0..all).collect();
            w.rng.shuffle(&mut order);
            for i in order.into_iter().skip(goal) {
                self.eyes[i].gone = true;
            }
            (w.goal, w.next) = (Some(goal), now + w.rng.uniform(STAY.0, STAY.1));
            return;
        }
        if self.shut || now < w.next || all == 0 {
            return;
        }
        let goal = w.goal.filter(|&g| g != here).unwrap_or_else(|| match w.draw(all) {
            g if g == here => (g + 1) % (all + 1), // always another one
            g => g,
        });
        w.goal = Some(goal);
        let comes = goal > here;
        let mut left = goal.abs_diff(here);
        if left > 0 {
            let some: Vec<usize> = (0..all).filter(|&i| self.eyes[i].stays() != comes).collect();
            self.eyes[*w.rng.choice(&some)].turn(comes);
            left -= 1;
        }
        let (a, b) = if left > 0 { STEP } else { STAY };
        w.next = now + w.rng.uniform(a, b);
    }

    /// Update every eye for the cursor at `pointer` (pixels on this monitor). Eyes on cells of
    /// `taken`, which other text uses, step aside. `changed` is called for each that looks
    /// different, with its number. Returns when the next step is needed at the latest, also if
    /// the cursor rests; that is `now` while something moves.
    pub fn step(
        &mut self, now: f64, pointer: (f64, f64), uptime: f64, taken: Option<&Grid>,
        mut changed: impl FnMut(usize, &Small),
    ) -> f64 {
        self.grow(now, uptime);
        self.come_and_go(now);
        let sync = now < self.sync_until;
        let m = Moment {
            now,
            dt: self.last.map_or(10.0, |last| (now - last).max(0.0)), // at first it looks there already
            pointer,
            cell: self.look.cell,
            hushed: self.shut,
            taken: taken.filter(|g| !g.is_empty()),
            sync: sync.then_some((now - self.sync_at) % 1.5 < 0.3),
            calm: now < self.calm_until,
        };
        self.last = Some(now);
        let cell = (self.look.cell.0 as i32, self.look.cell.1 as i32);
        let mut next = if sync { now } else { now + REST };
        for (i, e) in self.eyes.iter_mut().enumerate() {
            if e.size.is_some() && !shows(Rect::of(e.area(), cell), &self.solid) {
                e.unseen = true;
                e.leave(true);
                continue;
            }
            let (soon, draw) = e.step(&m);
            next = next.min(soon);
            if draw {
                changed(i, e);
            }
        }
        next
    }
}

fn away(a: Pos, b: Pos) -> f64 {
    ((a.0 - b.0) as f64 * 2.0).hypot((a.1 - b.1) as f64)
}
