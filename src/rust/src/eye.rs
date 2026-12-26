//! An ASCII eye that looks at the cursor, in place of the distro logo.
//!
//! Parts of this file are a translation of asciieye by excepterr
//! (https://github.com/excepterr/asciieye, MIT, notice below), by way of src/stareback/eye.py,
//! whose header says which parts.
//!
//! Everything here is pure: time, the cursor and random draws are passed in or seeded, so it is
//! tested without a screen or a clock. `Eye::busy` says when the eye moves, so the renderer can stop
//! drawing it while nothing does.
//!
//! asciieye's licence, which covers the translated parts:
//!
//!     MIT License
//!
//!     Copyright (c) 2026 excepterr
//!
//!     Permission is hereby granted, free of charge, to any person obtaining a copy
//!     of this software and associated documentation files (the "Software"), to deal
//!     in the Software without restriction, including without limitation the rights
//!     to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//!     copies of the Software, and to permit persons to whom the Software is
//!     furnished to do so, subject to the following conditions:
//!
//!     The above copyright notice and this permission notice shall be included in all
//!     copies or substantial portions of the Software.
//!
//!     THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//!     IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//!     FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//!     AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//!     LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//!     OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//!     SOFTWARE.
use crate::grid::{cell, hex, round, Cell, Colour, Grid};
use crate::rng::Rng;

pub const RAMP: &[u8] = b" .:-=+*#%@";
const OUTER: f64 = 0.17; // iris radius in projected units (about 1/3 of the width)
const PUPIL_R: f64 = 0.068; // pupil radius at scale 1
const LIMBAL: f64 = 0.018; // the dark ring at the iris edge
pub const GREYS: [Colour; 4] = [hex("#4a4f5a"), hex("#7c818c"), hex("#aeb3bd"), hex("#dfe3ea")];
pub const LID: Colour = hex("#5a1414");
pub const GLINT: Colour = hex("#ffffff");
const _: () = assert!(PUPIL_R * 1.12 < OUTER); // Eye::grid tests the pupil inside the iris branch

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pupil {
    #[default]
    Round,
    Slit,
    Double,
}

fn odd_pupil(shape: Pupil, u: f64, v: f64, r: f64) -> bool {
    match shape {
        Pupil::Slit => u.abs() < 0.3 * r * (1.0 - (v / (2.2 * r)).powi(2)),
        _ => (u.abs() - 0.95 * r).hypot(v) < 0.6 * r,
    }
}

/// Four steps from dim to full `accent`, blended toward `bg`.
pub fn shades(accent: Colour, bg: Colour) -> [Colour; 4] {
    let (a, b) = (accent.channels(), bg.channels());
    std::array::from_fn(|k| {
        let f = 0.35 + 0.65 * (k + 1) as f64 / 4.0;
        let [r, g, b] = std::array::from_fn(|i| round(b[i] as f64 + (a[i] - b[i]) as f64 * f) as u32);
        Colour::rgb(r, g, b)
    })
}

// --- shape: computed once per eye box ----------------------------------------------------------

/// What `Eye::grid` needs of one cell inside the almond, the same in every frame.
#[derive(Clone, Copy)]
struct Spot {
    r: i32,
    c: i32,
    ay: f64,
    n: [f64; 3], // the ball's normal
    arch: f64,
    edge_ok: bool,
    gx: f64,
    gy: f64,
    rim: f64,
}

/// An eye box of `width` x `height` cells. `aspect` is a cell's height over its width (about 1.9
/// for DejaVu Sans Mono).
#[derive(Clone)]
pub struct EyeShape {
    pub width: i32,
    pub height: i32,
    aspect: f64,
    spots: Vec<Spot>,
}

impl EyeShape {
    pub fn new(width: i32, height: i32, aspect: f64) -> EyeShape {
        let unit = 2.92 / width as f64; // almond half-width 1.46 across the box
        let mut spots = Vec::new();
        for r in 0..height {
            let ay = (r as f64 - (height - 1) as f64 / 2.0) * unit * aspect;
            for c in 0..width {
                let ax = (c as f64 - (width - 1) as f64 / 2.0) * unit;
                if ax.abs() >= 1.46 {
                    continue; // outside the almond: never drawn
                }
                let d = ax.hypot(ay);
                let n = if d < 1.0 {
                    [ax, ay, (1.0 - d * d).sqrt()]
                } else {
                    [ax / d, ay / d, 0.0] // the almond's corners: the ball's rim
                };
                let q = (1.0 - (ax / 1.46).powi(2)).clamp(0.0, 1.0);
                spots.push(Spot {
                    r,
                    c,
                    ay,
                    n,
                    arch: q.powf(0.75),
                    edge_ok: q > 0.02,
                    gx: ax + 0.16,
                    gy: ay + 0.14,
                    rim: 0.25 * (1.0 - n[2]),
                });
            }
        }
        EyeShape { width, height, aspect, spots }
    }
}

// --- motion ------------------------------------------------------------------------------------

/// A spring-damped value moving toward a target (asciieye's stiffness and damping).
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub pos: f64,
    pub vel: f64,
}

impl Spring {
    pub fn step(&mut self, target: f64, dt: f64) {
        // several small steps keep it stable when a frame comes late
        let n = (dt / 0.01).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as i32 {
            self.vel += ((target - self.pos) * 78.0 - self.vel * 14.5) * h;
            self.pos += self.vel * h;
        }
    }

    pub fn resting(&self, target: f64) -> bool {
        (target - self.pos).abs() < 0.004 && self.vel.abs() < 0.04
    }
}

const BLINK_LEN: f64 = 0.24;
const REST_BEFORE_GLANCE: f64 = 4.0;

/// Seeded random times: blinks every 3.4-6 s; glances every 2-6 s once the cursor rests.
#[derive(Clone)]
pub struct Events {
    blinks: Rng,
    glances: Rng, // own stream, so blink times do not depend on how often it ran
    next_blink: f64,
    blink_start: f64,
    next_glance: f64,
    glance: (f64, f64),
    pub none: bool, // no blinks and no glances, for comparing pictures
    pub stare: bool, // no glances
    pace: f64,       // the time between two blinks or glances, against the big eye's
}

impl Default for Events {
    fn default() -> Events {
        Events {
            blinks: Rng::new(11),
            glances: Rng::new(12),
            next_blink: 3.2,
            blink_start: -10.0,
            next_glance: f64::INFINITY,
            glance: (0.0, 0.0),
            none: false,
            stare: false,
            pace: 1.0,
        }
    }
}

impl Events {
    /// No blinks and no glances: somebody else moves the eye.
    pub fn none() -> Events {
        Events { none: true, ..Events::default() }
    }

    /// For one of many eyes, from time `t` on: its own rhythm, and half as many
    /// blinks and glances.
    pub fn small(seed: u64, t: f64) -> Events {
        let mut blinks = Rng::new(seed);
        let next_blink = t + blinks.uniform(1.0, 12.0);
        Events { blinks, glances: Rng::new(seed ^ 0xeee), next_blink, pace: 2.0, ..Events::default() }
    }

    /// A blink that was due before `t` is left out: after a pause many eyes would blink at once.
    pub fn postpone(&mut self, t: f64) {
        if t >= self.next_blink {
            self.next_blink = t + self.pace * self.blinks.uniform(3.4, 6.0);
        }
    }

    fn blinking(&self, t: f64) -> bool {
        (0.0..BLINK_LEN).contains(&(t - self.blink_start))
    }

    /// 0 open .. 1 shut, a sine over the blink, as asciieye does.
    fn blink_amount(&mut self, t: f64) -> f64 {
        if !self.none && t >= self.next_blink && t - self.blink_start > BLINK_LEN {
            self.blink_start = t;
            self.next_blink = t + self.pace * self.blinks.uniform(3.4, 6.0);
        }
        let phase = (t - self.blink_start) / BLINK_LEN;
        if (0.0..1.0).contains(&phase) {
            (std::f64::consts::PI * phase).sin()
        } else {
            0.0
        }
    }

    /// A small (yaw, pitch) offset that changes now and then while the cursor rests.
    fn glance_offset(&mut self, t: f64, rested_for: f64) -> (f64, f64) {
        if self.none || self.stare || rested_for < REST_BEFORE_GLANCE {
            self.glance = (0.0, 0.0);
            self.next_glance = if self.stare { f64::INFINITY } else { t + (REST_BEFORE_GLANCE - rested_for) };
        } else if t >= self.next_glance {
            self.glance = (self.glances.uniform(-0.28, 0.28), self.glances.uniform(-0.16, 0.16));
            self.next_glance = t + self.pace * self.glances.uniform(2.0, 6.0);
        }
        self.glance
    }

    fn next_event(&self, t: f64, rested_for: f64) -> f64 {
        let blink = if t < self.next_blink { self.next_blink } else { t + BLINK_LEN };
        blink.min(if rested_for >= REST_BEFORE_GLANCE {
            self.next_glance
        } else {
            t + (REST_BEFORE_GLANCE - rested_for)
        })
    }
}

/// Somebody clicked on an eye: it squeezes shut, opens halfway, and takes its time. Again and again
/// takes longer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hurt {
    at: f64,
    from: f64,
    pub count: i32, // clicks in a row; 0: never
}

impl Hurt {
    pub fn click(&mut self, t: f64) {
        self.from = self.lids(t);
        self.count = if self.count > 0 && t - self.at < 4.0 { (self.count + 1).min(6) } else { 1 };
        self.at = t;
    }

    /// When it is over.
    pub fn until(&self) -> f64 {
        if self.count == 0 { f64::NEG_INFINITY } else { self.at + 1.2 + 0.8 * self.count as f64 }
    }

    /// How far the lids still open, 0 to 1.
    pub fn lids(&self, t: f64) -> f64 {
        let end = self.until();
        if t >= end {
            return 1.0;
        }
        let k = t - self.at;
        let way = |a: f64, b: f64, u: f64| a + (b - a) * u.clamp(0.0, 1.0);
        match k {
            k if k < 0.34 => way(self.from, 0.0, k / 0.07),
            k if t < end - 0.5 => way(0.0, 0.45, (k - 0.34) / 0.25),
            _ => way(0.45, 1.0, 1.0 - (end - t) / 0.5),
        }
    }
}

/// Gaze, pupil and lids, stepped by the renderer with the cursor's offset from the eye.
#[derive(Clone)]
pub struct Eye {
    pub shape: EyeShape,
    iris: [Colour; 4],
    pub yaw: Spring,
    pub pitch: Spring,
    pub pupil: f64,
    pub lid_base: f64,
    pub events: Events,
    last_t: Option<f64>,
    last_cursor: Option<(i32, i32)>,
    rested_since: f64,
    target: (f64, f64),
    pupil_target: f64,
    pub blink: f64,
    blinking: bool,
    pub pupil_shape: Pupil,
    pub wide: f64, // the iris against its usual size
}

pub const LID_BASE: f64 = 0.85;

impl Eye {
    pub fn new(shape: EyeShape, accent: Colour, bg: Colour) -> Eye {
        Eye {
            shape,
            iris: shades(accent, bg),
            yaw: Spring::default(),
            pitch: Spring::default(),
            pupil: 1.0,
            lid_base: LID_BASE,
            events: Events::default(),
            last_t: None,
            last_cursor: None,
            rested_since: 0.0,
            target: (0.0, 0.0),
            pupil_target: 1.0,
            blink: 0.0,
            blinking: false,
            pupil_shape: Pupil::Round,
            wide: 1.0,
        }
    }

    /// (yaw, pitch, nearness 0..1) for a cursor `dx`, `dy` pixels from the eye's centre.
    pub fn aim(dx: f64, dy: f64) -> (f64, f64, f64) {
        let yaw = (dx / 1600.0 * 0.9).clamp(-0.62, 0.62);
        let pitch = (dy / 1600.0 * 0.9).clamp(-0.46, 0.46);
        (yaw, pitch, (1.0 - dx.hypot(dy) / 900.0).clamp(0.0, 1.0))
    }

    /// Nobody saw it for a while: it looks at the cursor already, and has not just blinked.
    pub fn catch_up(&mut self, t: f64, dx: f64, dy: f64) {
        let (yaw, pitch, near) = Eye::aim(dx, dy);
        (self.yaw.pos, self.yaw.vel, self.pitch.pos, self.pitch.vel) = (yaw, 0.0, pitch, 0.0);
        self.pupil = 1.12 - 0.46 * near;
        self.events.postpone(t);
        self.last_t = Some(t);
    }

    pub fn step(&mut self, t: f64, dx: f64, dy: f64) {
        let dt = self.last_t.map_or(0.0, |last| (t - last).clamp(0.0, 0.25));
        self.last_t = Some(t);
        let cursor = Some((round(dx), round(dy)));
        if cursor != self.last_cursor {
            self.rested_since = t;
            self.last_cursor = cursor;
        }
        let (yaw, pitch, near) = Eye::aim(dx, dy);
        let (gy, gp) = self.events.glance_offset(t, t - self.rested_since);
        self.target = ((yaw + gy).clamp(-0.62, 0.62), (pitch + gp).clamp(-0.46, 0.46));
        self.yaw.step(self.target.0, dt);
        self.pitch.step(self.target.1, dt);
        self.pupil_target = 1.12 - 0.46 * near;
        self.pupil += (self.pupil_target - self.pupil) * (dt * 11.0).min(1.0);
        self.blink = self.events.blink_amount(t);
        self.blinking = self.events.blinking(t); // 0 at its first instant, but under way
    }

    /// True while anything is still moving: gaze, pupil or a blink.
    pub fn busy(&self) -> bool {
        !(self.yaw.resting(self.target.0)
            && self.pitch.resting(self.target.1)
            && (self.pupil - self.pupil_target).abs() < 0.01
            && !self.blinking)
    }

    pub fn next_wake(&self, t: f64, fps: f64) -> f64 {
        if self.busy() {
            return t + 1.0 / fps;
        }
        self.events.next_event(t, t - self.rested_since)
    }

    // -- shading --------------------------------------------------------------------------------

    /// The eye's cells in screen coordinates; empty cells are left out. It runs at the eye's
    /// frame rate while the eye moves, so the costly sums (the fibres) come last and only for
    /// the cells that need them. Each sum keeps the Python program's order, so the cells are the
    /// same (tests/oracle.rs).
    pub fn grid(&self, col0: i32, row0: i32) -> Grid {
        let shape = &self.shape;
        let (yaw, pitch) = (self.yaw.pos, self.pitch.pos);
        let (sy, cy) = (-yaw).sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let lid = self.lid_base * (1.0 - self.blink);
        let lid_lo = lid * 0.9;
        let pupil_r = PUPIL_R * self.pupil;
        let shift = pitch * 0.32;
        let (shift_up, shift_lo) = (shift * 0.62, shift * 0.34);
        let row_h = shape.aspect * 2.92 / shape.width as f64;
        let (edge_up, edge_lo) = (row_h * 0.55, row_h * 0.45);
        let lid_cell = cell(if lid > 0.08 { '=' } else { '-' }, LID);
        let (glint_x, glint_y) = (yaw * 0.9, pitch * 0.9);
        let outer = OUTER * self.wide;
        let inner = outer - LIMBAL;
        let top = RAMP.len() - 1;
        let mut out = Grid::with_room(row0, col0, shape.height, shape.width);
        for s in &shape.spots {
            let ty = s.ay;
            let uy = -lid * s.arch + shift_up;
            let ly = lid_lo * s.arch + shift_lo;
            let pos = (row0 + s.r, col0 + s.c);
            if !(uy < ty && ty < ly) {
                // lid edges: the cell just outside the opening, about half a row thick
                let (up, lo) = (uy - ty, ty - ly);
                if s.edge_ok && (0.0 <= up && up < edge_up || 0.0 <= lo && lo < edge_lo) {
                    out.put(pos, lid_cell);
                }
                continue;
            }
            // turn the ball: yaw about the vertical axis, pitch about the horizontal one
            let [nx, ny, nz] = s.n;
            let x1 = nx * cy + nz * sy;
            let z1 = -nx * sy + nz * cy;
            let z2 = ny * sp + z1 * cp + 0.50;
            let proj = 0.54 / if z2 > 0.35 { z2 } else { 0.35 };
            let (u, v) = (x1 * proj, (ny * cp - z1 * sp) * proj);
            let rad = u.hypot(v);
            if rad < outer {
                if (s.gx - glint_x).powi(2) + (s.gy - glint_y).powi(2) < 0.006 {
                    out.put(pos, cell('@', GLINT));
                    continue;
                }
                let dark = match self.pupil_shape {
                    Pupil::Round => rad < pupil_r,
                    odd => odd_pupil(odd, u, v, pupil_r),
                };
                if dark {
                    continue; // the pupil: background shows through
                }
            }
            // the lid's shadow: two smoothsteps
            let a = ((ty - uy) / 0.14).clamp(0.0, 1.0);
            let b = ((ly - ty) / 0.06).clamp(0.0, 1.0);
            let shade = 0.35 + 0.65 * (a * a * (3.0 - 2.0 * a) * (b * b * (3.0 - 2.0 * b)));
            let (lum, colour) = if rad < outer {
                let fib = 0.42 + 0.58 * ((v.atan2(u) * 28.0 + (rad * 25.0).sin() * 1.6).sin()).abs();
                let lum = fib * (if rad > inner { 0.3 } else { 1.0 }) * shade;
                (lum, self.iris[((lum * 4.0) as usize).min(3)])
            } else {
                let lum = (0.95 - (rad - outer) * 1.6 - s.rim).clamp(0.22, 1.0) * shade;
                (lum, GREYS[((lum * 4.0) as usize).min(3)])
            };
            let k = (lum * (top + 1) as f64) as usize;
            if k > 0 {
                out.put(pos, Cell { ch: RAMP[k.min(top)] as char, colour });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye() -> Eye {
        Eye::new(EyeShape::new(43, 20, 24.0 / 13.0), hex("#34e2e2"), hex("#0b0e14"))
    }

    #[test]
    fn it_follows_and_comes_to_rest() {
        let mut e = eye();
        let mut t = 0.0;
        while t < 2.0 {
            e.step(t, 1200.0, -300.0);
            t += 0.05;
        }
        assert!((e.yaw.pos - 0.62).abs() < 0.06 && e.pitch.pos < 0.0);
        assert!(!e.busy());
        assert!(e.next_wake(t, 20.0) > t);
    }

    #[test]
    fn a_click_hurts_for_a_while() {
        let mut h = Hurt::default();
        assert_eq!(h.lids(0.0), 1.0);
        h.click(10.0);
        assert!(h.lids(10.0) == 1.0 && h.lids(10.2) == 0.0);
        assert!((h.lids(11.0) - 0.45).abs() < 1e-9 && h.lids(h.until()) == 1.0);
        let once = h.until() - 10.0;
        h.click(11.0);
        h.click(12.0);
        assert!(h.until() - 12.0 > once + 1.0, "again and again takes longer");
        // never a jump
        let mut last = h.lids(12.0);
        for k in 1..600 {
            let now = h.lids(12.0 + k as f64 / 100.0);
            assert!((now - last).abs() < 0.2);
            last = now;
        }
        h.click(60.0);
        assert_eq!(h.count, 1);
    }

    #[test]
    fn it_blinks_every_few_seconds() {
        let mut e = eye();
        let mut blinks = 0;
        let mut was = false;
        for k in 0..20 * 60 {
            e.step(k as f64 / 20.0, 0.0, 0.0);
            let shut = e.blink > 0.5;
            blinks += (shut && !was) as i32;
            was = shut;
        }
        assert!((10..=18).contains(&blinks), "{blinks}");
    }
}
