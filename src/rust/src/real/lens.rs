//! Pictures of the eye -> what an old camera makes of them -> light on the background.
//!
//! All sums are done in linear light on planes of `W` x `H`, half the size of the clips the look
//! was approved with, or for the small eyes beside the big one on a quarter of these pixels (`Size`). Only what the pool of light reaches is computed, and that in two steps:
//! `expose` makes the picture, `print` adds the grain and lays it on the background. While only the
//! gaze moves both can be done for the ball alone, which is a fifth of the work: the planes keep the
//! rest as it was, and the grain is the same until the next whole picture, so no border shows.
use super::pack::{half, Error, Pack, Rings, FILE, H, LEFT, TOP, W};
use crate::grid::Colour;
use crate::rng::Rng;

const BALL: f32 = 81.5; // the eyeball's radius, as the iris moves on it
const IRIS: f32 = 38.3;
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
const NOISE: usize = 512; // the side of a noise plane, which repeats
const SPARE: f32 = 0.0006; // where the pool lets less through nothing is computed

const AROUND: usize = 8; // pixels around the ball that are renewed with it

type Planes = [Vec<f32>; 3];
type Spans = [(usize, usize)]; // per row, from where to where

/// How large the planes are. Lengths are given in the pixels of `FINE`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Size {
    pub step: usize, // so many pixels of a stored picture are one
    pub w: usize,
    pub h: usize,
}

pub const FINE: Size = Size { step: 1, w: W, h: H };
pub const COARSE: Size = Size { step: 2, w: W / 2, h: H / 2 };

impl Size {
    fn n(self) -> usize {
        self.w * self.h
    }

    fn s(self) -> f32 {
        self.step as f32
    }

    fn middle(self) -> (f32, f32) {
        (self.w as f32 / 2.0, self.h as f32 / 2.0)
    }

    /// The clips' pixels from the eye's centre to the middle of this one.
    fn place(self, x: usize, y: usize) -> (f32, f32) {
        let (cx, cy) = self.middle();
        ((x as f32 + 0.5 - cx) * 2.0 * self.s(), (y as f32 + 0.5 - cy) * 2.0 * self.s())
    }

    /// Where the iris's middle is, and the cosines it is foreshortened by.
    fn iris_at(self, yaw: f64, pitch: f64) -> (f32, f32, f32, f32) {
        let (sy, cy) = (yaw.to_radians() as f32).sin_cos();
        let (sp, cp) = (pitch.to_radians() as f32).sin_cos();
        let ((x, y), ball) = (self.middle(), BALL / self.s());
        (x + ball * sy * cp, y - ball * sp, cy.max(0.5), cp.max(0.5))
    }

    /// A box with `by` more on each side.
    fn wider(self, [x0, y0, x1, y1]: [usize; 4], by: usize) -> [usize; 4] {
        let by = by / self.step;
        [x0.saturating_sub(by), y0.saturating_sub(by), (x1 + by).min(self.w), (y1 + by).min(self.h)]
    }
}

/// Which eye it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Person {
    Amber,
    Blue,
    Dark,
    Black, // no white, no iris
}

/// What it is seen in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Light {
    Day,
    Night,
    Infrared,
}

/// One frame of the eye.
#[derive(Clone, Debug)]
pub enum Pose {
    /// The mean of these stored pictures.
    Stored(Vec<i32>),
    /// Any gaze and lid (degrees, 0 open .. 1 shut), mixed from the stored ones around it.
    Free(f64, f64, f64),
}

#[derive(Clone, Debug)]
pub struct Shot {
    pub pose: Pose,
    pub gain: f32,
    pub zoom: f32,
    pub grain: f32,
    pub frame: u64, // for the noise
}

/// A tile, its width and height, and the part of it a moving eyeball changes.
pub type Made<'a> = (&'a [u32], (usize, usize), [usize; 4]);

/// How much of the tile is made anew.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    All,
    Ball,
}

/// What is the same for every eye. Making it takes a while (see `Room::new`).
pub struct Room {
    pools: [Pool; 2], // `FINE`, `COARSE`
    noise: [Vec<f32>; 4],
    dither: Vec<f32>, // evenly -0.5 .. 0.5 of a step
}

/// The pool of light.
struct Pool {
    light: Vec<f32>,
    spans: Vec<(usize, usize)>, // what it reaches
}

pub struct Lens {
    size: Size,
    bg: Colour,
    look: (Person, Light),
    gain: Option<Planes>, // the look's light map
    rings: Rings,
    s: Planes,      // the picture
    t: Planes,      // exposed
    hot: Vec<f32>,  // what blooms
    wide: Vec<f32>, // blurred
    glare: [usize; 4], // where `hot` is not 0: x and y from, x and y to
    luma: Vec<f32>, // with the grain
    red: Vec<f32>,  // against the luma
    blue: Vec<f32>,
    soft: [Vec<f32>; 3], // luma, red, blue, blurred
    iris: Vec<f32>, // in the pack's area
    ball: Vec<f32>,
    moved: [Vec<f32>; 5],
    lids: [Vec<f32>; 4],
    pass: Vec<f32>, // the pool, as large as it is seen
    seen: Vec<f32>, // the veil
    had: Option<(Pose, f32)>, // what the whole of `t` shows, and its gain
    /// Pictures made so far, and how many of them without a stored one that was not there yet.
    pub made: u64,
    pub short: u64,
    pub tile: Vec<u32>,
}

pub fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// The two curves of a screen, fitted so that eight can be done at a time: off by less than a tenth
/// of a step, and by less than 0.2 %.
#[inline(always)]
fn screen(v: f32) -> f32 {
    let a = v.sqrt();
    let high = 0.833_582_7 * a + 0.298_242_2 * a.sqrt() - 0.076_928_9 - 0.055_257_1 * v;
    if v <= 0.0031308 { v * 12.92 } else { high }
}

#[inline(always)]
fn linear(v: f32) -> f32 {
    let high = 0.000_954_06 + v * (0.031_152_1 + v * (0.540_162_5 + v * (0.571_107_9 - v * 0.144_837)));
    if v <= 0.04045 { v / 12.92 } else { high }
}

#[inline(always)]
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn planes(n: usize) -> Planes {
    std::array::from_fn(|_| vec![0.0; n])
}

fn kernel(sigma: f32) -> Vec<f32> {
    let r = ((3.0 * sigma + 0.5) as i32).max(1);
    let k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let sum: f32 = k.iter().sum();
    k.iter().map(|v| v / sum).collect()
}

/// Runs `$body` compiled for AVX2 where the processor has it: the same sums, eight at a time.
macro_rules! wide {
    ($body:expr) => {{
        #[cfg(target_arch = "x86_64")]
        {
            #[target_feature(enable = "avx2,fma")]
            fn fast<T>(f: impl FnOnce() -> T) -> T {
                f()
            }
            if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") {
                // SAFETY: the processor has both, asked just now
                unsafe { fast(#[inline(always)] || $body) }
            } else {
                $body
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        $body
    }};
}

/// A gaussian blur, edges repeated; only the rows and columns in `spans` are right.
fn blur(size: Size, a: &[f32], sigma: f32, spans: &Spans, out: &mut [f32]) {
    let k = kernel(sigma / size.s());
    // the kernel's size is known when this is compiled: its sums need no loop
    wide!(match k.len() / 2 {
        1 => blur_::<1>(size, a, &k, spans, out),
        2 => blur_::<2>(size, a, &k, spans, out),
        3 => blur_::<3>(size, a, &k, spans, out),
        4 => blur_::<4>(size, a, &k, spans, out),
        5 => blur_::<5>(size, a, &k, spans, out),
        7 => blur_::<7>(size, a, &k, spans, out),
        8 => blur_::<8>(size, a, &k, spans, out),
        r => unreachable!("no blur reaches {r} pixels"),
    })
}

#[inline(always)]
fn blur_<const R: usize>(size: Size, a: &[f32], k: &[f32], spans: &Spans, out: &mut [f32]) {
    let k: [f32; 32] = std::array::from_fn(|i| k.get(R + i).copied().unwrap_or(0.0)); // from the middle out
    let (w, h) = (size.w, size.h);
    let mut row = [0.0f32; W + 32];
    for (y, &(x0, x1)) in spans.iter().enumerate().filter(|(_, s)| s.0 < s.1) {
        // down first, over what the pixels beside need as well
        let (a0, a1) = (x0.saturating_sub(R), (x1 + R).min(w));
        let n = a1 - a0;
        let line = |y: usize| &a[y * w + a0..y * w + a0 + n];
        let up: [&[f32]; 16] = std::array::from_fn(|i| line(y.saturating_sub(i.min(R))));
        let down: [&[f32]; 16] = std::array::from_fn(|i| line((y + i.min(R)).min(h - 1)));
        let to = &mut row[R + a0..R + a0 + n];
        for x in 0..n {
            let mut v = up[0][x] * k[0];
            for i in 1..=R {
                v += (up[i][x] + down[i][x]) * k[i];
            }
            to[x] = v;
        }
        // the picture's edge goes on
        if a0 == 0 {
            let edge = row[R];
            row[..R].fill(edge);
        }
        if a1 == w {
            let edge = row[R + w - 1];
            row[R + w..2 * R + w].fill(edge);
        }
        let n = x1 - x0;
        let from = &row[x0..x0 + n + 2 * R];
        let left: [&[f32]; 16] = std::array::from_fn(|i| &from[R - i.min(R)..R - i.min(R) + n]);
        let right: [&[f32]; 16] = std::array::from_fn(|i| &from[R + i.min(R)..R + i.min(R) + n]);
        for (x, o) in out[y * w + x0..y * w + x1].iter_mut().enumerate() {
            let mut v = left[0][x] * k[0];
            for i in 1..=R {
                v += (left[i][x] + right[i][x]) * k[i];
            }
            *o = v;
        }
    }
}

const Q: usize = 4; // pixels each way that a wide blur takes as one
const QW: usize = W / Q;
const QH: usize = H.div_ceil(Q);

/// A blur by 9 pixels of what lies in the box `from`, added to `out` with this weight. So wide a one
/// can be done on a sixteenth of the pixels.
#[inline(always)]
fn halo(size: Size, a: &[f32], from: [usize; 4], spans: &Spans, weight: f32, out: &mut Planes) {
    let (w, h) = (size.w, size.h);
    let (qw, qh) = (w / Q, h.div_ceil(Q));
    let [x0, y0, x1, y1] = [from[0] / Q, from[1] / Q, from[2].div_ceil(Q), from[3].div_ceil(Q)];
    let k = kernel(9.0 / size.s() / Q as f32);
    let r = k.len() / 2;
    let mut small = [[0.0f32; QW]; QH];
    for y in y0 * Q..(y1 * Q).min(h) {
        let to = &mut small[y / Q][x0..x1];
        for (o, px) in to.iter_mut().zip(a[y * w + x0 * Q..y * w + x1 * Q].as_chunks::<Q>().0) {
            *o += px.iter().sum::<f32>() / (Q * Q) as f32;
        }
    }
    let (cx0, cx1) = (x0.saturating_sub(r), (x1 + r).min(qw));
    let (cy0, cy1) = (y0.saturating_sub(r), (y1 + r).min(qh));
    let mut side = [[0.0f32; QW]; QH];
    for y in y0..y1 {
        for (x, o) in side[y].iter_mut().enumerate().take(cx1).skip(cx0) {
            *o = k.iter().enumerate().filter_map(|(i, k)| Some(small[y].get((x + i).checked_sub(r)?)? * k)).sum();
        }
    }
    let mut both = [[0.0f32; QW]; QH];
    for (y, to) in both.iter_mut().enumerate().take(cy1).skip(cy0) {
        for (i, k) in k.iter().enumerate() {
            let Some(from) = (y + i).checked_sub(r).filter(|y| *y < qh) else { continue };
            to[cx0..cx1].iter_mut().zip(&side[from][cx0..cx1]).for_each(|(o, v)| *o += v * k);
        }
    }
    let reach = within(spans, [cx0 * Q, cy0 * Q, cx1 * Q, (cy1 * Q).min(h)]);
    let mut line = [0.0f32; W];
    for (y, &(x0, x1)) in reach.iter().enumerate().filter(|(_, s)| s.0 < s.1) {
        let fy = ((y as f32 + 0.5) / Q as f32 - 0.5).clamp(0.0, (qh - 1) as f32);
        let (j, v) = ((fy as usize).min(qh - 2), fy - (fy as usize).min(qh - 2) as f32);
        let row: [f32; QW] = std::array::from_fn(|i| both[j][i] * (1.0 - v) + both[j + 1][i] * v);
        for (x, o) in line.iter_mut().enumerate().take(x1).skip(x0) {
            let fx = ((x as f32 + 0.5) / Q as f32 - 0.5).clamp(0.0, (qw - 1) as f32);
            let i = (fx as usize).min(qw - 2);
            let u = fx - i as f32;
            *o = (row[i] * (1.0 - u) + row[i + 1] * u) * weight;
        }
        for p in out.iter_mut() {
            p[y * w + x0..y * w + x1].iter_mut().zip(&line[x0..x1]).for_each(|(o, v)| *o += v);
        }
    }
}

/// `n` values of a noise plane, from `x` in row `y` on; the rows repeat.
#[inline(always)]
fn row_of(plane: &[f32], (x, y): (usize, usize), n: usize) -> &[f32] {
    let from = y % NOISE * NOISE + x;
    &plane[from..from + n]
}

/// Normal noise that repeats, blurred by `sigma`.
fn grain(rng: &mut Rng, sigma: f32) -> Vec<f32> {
    let n = NOISE;
    let mut a = Vec::with_capacity(n * n);
    while a.len() < n * n {
        let far = (-2.0 * (1.0 - rng.random()).ln()).sqrt();
        let (sin, cos) = (std::f64::consts::TAU * rng.random()).sin_cos();
        a.extend([(far * cos) as f32, (far * sin) as f32]);
    }
    let k = kernel(sigma);
    let r = k.len() / 2;
    let mut down = vec![0.0f32; n * n];
    for (y, to) in down.chunks_exact_mut(n).enumerate() {
        for (d, w) in k.iter().enumerate() {
            let from = (y + n + d - r) % n * n;
            to.iter_mut().zip(&a[from..from + n]).for_each(|(o, v)| *o += v * w);
        }
    }
    a.fill(0.0);
    let mut row = vec![0.0f32; n + 2 * r];
    for (to, from) in a.chunks_exact_mut(n).zip(down.chunks_exact(n)) {
        row[..r].copy_from_slice(&from[n - r..]);
        row[r..r + n].copy_from_slice(from);
        row[r + n..].copy_from_slice(&from[..r]);
        for (d, w) in k.iter().enumerate() {
            to.iter_mut().zip(&row[d..d + n]).for_each(|(o, v)| *o += v * w);
        }
    }
    a
}

/// A stored picture, its share, and its gaze where the ball has to be moved.
type Mixed = (std::sync::Arc<super::pack::Picture>, f32, Option<(f64, f64)>);

impl Room {
    /// Takes some 20 ms: not for the thread that draws.
    pub fn new() -> Room {
        let mut rng = Rng::new(5);
        let noise = [grain(&mut rng, 0.55), grain(&mut rng, 1.7), grain(&mut rng, 1.7), grain(&mut rng, 1.7)];
        // a hair less than half a step, so that nothing is ever rounded up
        let dither = (0..NOISE * NOISE).map(|_| (rng.random() as f32 - 0.5) * 0.998).collect();
        Room { pools: [FINE, COARSE].map(Pool::new), noise, dither }
    }
}

impl Room {
    fn pool(&self, size: Size) -> &Pool {
        &self.pools[size.step - 1]
    }
}

impl Pool {
    fn new(size: Size) -> Pool {
        let (w, h) = (size.w, size.h);
        let mut light = vec![0.0; size.n()];
        let mut spans = vec![(0, 0); h];
        for y in 0..h {
            for x in 0..w {
                let (u, v) = size.place(x, y);
                let r2 = (u / 1.55).powi(2) + v * v;
                let q = (1.0 - r2.sqrt() / 414.0).clamp(0.0, 1.0);
                let p = 0.95 * (-(r2 / (111.0 * 111.0)).powf(1.25)).exp() + 0.05 * (-r2 / (170.0 * 170.0)).exp();
                light[y * w + x] = p * q * q * (3.0 - 2.0 * q);
                // the tile's rim stays dark, for it goes on around the tile
                let inside = x > 0 && y > 0 && x < w - 1 && y < h - 1;
                if inside && light[y * w + x] > SPARE {
                    let s = &mut spans[y];
                    *s = if s.1 == 0 { (x, x + 1) } else { (s.0, x + 1) };
                }
            }
        }
        Pool { light, spans }
    }
}

impl Default for Room {
    fn default() -> Room {
        Room::new()
    }
}

/// The spans within x and y from, x and y to.
fn within(spans: &Spans, [x0, y0, x1, y1]: [usize; 4]) -> Vec<(usize, usize)> {
    let cut = |(y, s): (usize, &(usize, usize))| {
        let s = (s.0.max(x0), s.1.min(x1));
        if (y0..y1).contains(&y) && s.0 < s.1 { s } else { (0, 0) }
    };
    spans.iter().enumerate().map(cut).collect()
}

impl Lens {
    pub fn new(bg: Colour, size: Size) -> Lens {
        let n = size.n();
        let plane = || vec![0.0; n];
        Lens {
            size,
            bg,
            look: (Person::Amber, Light::Day),
            gain: None,
            rings: vec![],
            s: planes(n),
            t: planes(n),
            hot: plane(),
            wide: plane(),
            glare: [0; 4],
            luma: plane(),
            red: plane(),
            blue: plane(),
            soft: planes(n),
            iris: vec![],
            ball: vec![],
            moved: Default::default(),
            lids: Default::default(),
            pass: vec![],
            seen: vec![],
            had: None,
            made: 0,
            short: 0,
            tile: vec![bg.0; n],
        }
    }

    /// How wide and high the tile is.
    pub fn size(&self) -> (usize, usize) {
        (self.size.w, self.size.h)
    }

    /// The part of the tile that `Part::Ball` makes: x, y, width, height.
    pub fn near(&self, pack: &Pack) -> [usize; 4] {
        let area = half(pack.area(), self.size.step);
        let [x0, y0, x1, y1] = self.size.wider([area[0], area[1], area[0] + area[2], area[1] + area[3]], AROUND);
        [x0, y0, x1 - x0, y1 - y0]
    }

    /// How much light may be seen where from now on, 0..1, with the eye this much enlarged: `veil` gets
    /// a pixel of the tile and its place, in the clips' pixels from the eye's centre.
    pub fn veil(&mut self, room: &Room, zoom: f32, veil: impl Fn(usize, usize, f32, f32) -> f32) {
        let Size { w, h, .. } = self.size;
        let pool = room.pool(self.size);
        for plane in [&mut self.seen, &mut self.pass] {
            plane.clear();
            plane.resize(w * h, 0.0);
        }
        for (y, &(x0, x1)) in pool.spans.iter().enumerate() {
            for x in x0..x1 {
                let (u, v) = self.size.place(x, y);
                self.seen[y * w + x] = veil(x, y, u * zoom, v * zoom).max(0.0);
                // the pool stays where it is when the eye comes nearer
                self.pass[y * w + x] = if zoom == 1.0 {
                    pool.light[y * w + x]
                } else {
                    let (cx, cy) = self.size.middle();
                    let (px, py) = ((x as f32 + 0.5 - cx).mul_add(zoom, cx).floor(), (y as f32 + 0.5 - cy).mul_add(zoom, cy).floor());
                    let inside = px >= 0.0 && py >= 0.0 && px < w as f32 && py < h as f32;
                    if inside { pool.light[py as usize * w + px as usize] } else { 0.0 }
                };
            }
        }
    }

    /// Take another eye and light from now on.
    pub fn choose(&mut self, pack: &Pack, person: Person, light: Light) -> Result<(), Error> {
        let who = match person {
            Person::Amber | Person::Black => "amber",
            Person::Blue => "blue",
            Person::Dark => "dark",
        };
        let wanted = match light {
            Light::Day => "day",
            Light::Night => "night",
            Light::Infrared => "ir",
        };
        (self.look, self.gain, self.rings, self.had) = ((person, light), None, vec![], None);
        let Some((g, w, h, rings)) = pack.look(&format!("{who}-{wanted}")) else {
            if (who, wanted) != ("amber", "day") {
                self.look.0 = Person::Amber; // the file does not have it
                self.look.1 = Light::Day;
            }
            return Ok(());
        };
        let Size { w: wide, h: high, .. } = self.size;
        let s = self.size.s();
        let mut full = planes(self.size.n());
        for y in 0..high {
            let fy = (((y as f32 + 0.5) * s + TOP as f32) * h as f32 / FILE.1 as f32 - 0.5).clamp(0.0, (h - 1) as f32);
            let (j, v) = ((fy as usize).min(h - 2), fy - (fy as usize).min(h - 2) as f32);
            for x in 0..wide {
                let fx = (((x as f32 + 0.5) * s + LEFT as f32) * w as f32 / FILE.0 as f32 - 0.5).clamp(0.0, (w - 1) as f32);
                let (i, u) = ((fx as usize).min(w - 2), fx - (fx as usize).min(w - 2) as f32);
                for (c, plane) in full.iter_mut().enumerate() {
                    let at = |j: usize, i: usize| g[(j * w + i) * 3 + c];
                    plane[y * wide + x] = (at(j, i) * (1.0 - u) + at(j, i + 1) * u) * (1.0 - v)
                        + (at(j + 1, i) * (1.0 - u) + at(j + 1, i + 1) * u) * v;
                }
            }
        }
        (self.gain, self.rings) = (Some(full), rings);
        Ok(())
    }

    /// The pictures' mean, or their mix, into `s`; and what of the iris and the ball is seen. False,
    /// and nothing is changed, if most of the pictures are not there yet.
    fn mix(&mut self, pack: &mut Pack, pose: &Pose, spans: &Spans) -> Result<bool, Error> {
        type Part = (usize, f32, Option<(f64, f64)>); // a picture, its share, the gaze it has
        let list: Vec<Part> = match pose {
            Pose::Stored(k) => k.iter().filter(|i| **i >= 0).map(|i| (*i as usize, 1.0 / k.len() as f32, None)).collect(),
            Pose::Free(y, p, l) => pack.around(*y, *p, *l).into_iter().map(|(i, w, g)| (i, w, Some(g))).collect(),
        };
        let mut there = Vec::with_capacity(list.len());
        for (i, w, gaze) in &list {
            if let Some(p) = pack.picture(*i)? {
                there.push((p, *w, *gaze));
            }
        }
        let (all, mut have): (f32, f32) = (list.iter().map(|l| l.1).sum(), there.iter().map(|l| l.1).sum());
        if have < 0.5 * all {
            // it moves faster than pictures come: better one that is not quite right than to stand still
            if let Pose::Free(y, p, l) = pose {
                there.extend(pack.nearest(*y, *p, *l).into_iter().map(|(p, w, g)| (p, w * all - have, Some(g))));
                have = there.iter().map(|l| l.1).sum();
            }
            if have < 0.5 * all {
                return Ok(false);
            }
            self.short += (there.len() >= list.len()) as u64;
        }
        self.short += (there.len() < list.len()) as u64;
        if have > 0.0 {
            there.iter_mut().for_each(|p| p.1 *= all / have);
        }
        let free = if let Pose::Free(y, p, _) = pose { Some(self.size.iris_at(*y, *p)) } else { None };
        if self.size == COARSE {
            let area = pack.area();
            there.iter_mut().for_each(|p| p.0 = p.0.small(area));
        }
        wide!(self.mix_(half(pack.area(), self.size.step), &there, free, spans));
        Ok(true)
    }

    #[inline(always)]
    fn mix_(&mut self, area: [usize; 4], list: &[Mixed], free: Option<(f32, f32, f32, f32)>, spans: &Spans) {
        let [bx, by, bw, bh] = area;
        let (wide, n) = (self.size.w, bw * bh);
        let empty = |v: &mut Vec<f32>| {
            v.clear();
            v.resize(n, 0.0);
        };
        empty(&mut self.iris);
        empty(&mut self.ball);
        self.moved.iter_mut().for_each(empty);
        self.lids.iter_mut().for_each(empty);
        for (p, from) in self.s.iter_mut().zip(0..3) {
            for (y, &(x0, x1)) in spans.iter().enumerate() {
                let row = y * wide + x0..y * wide + x1;
                p[row.clone()].fill(0.0);
                for (pic, w, _) in list {
                    let w = w / 65535.0;
                    p[row.clone()].iter_mut().zip(&pic.rgb[from][row.clone()]).for_each(|(o, v)| *o += w * *v as f32);
                }
            }
        }
        // the ball of each picture, moved to the wanted gaze: colour and shares, and the lids alone
        for (p, w, gaze) in list {
            let w = *w;
            let byte = w / 255.0;
            self.ball.iter_mut().zip(&p.ball).for_each(|(o, v)| *o += byte * *v as f32);
            let (Some(to), Some(gaze)) = (free, gaze) else {
                self.iris.iter_mut().zip(&p.iris).for_each(|(o, v)| *o += byte * *v as f32);
                continue;
            };
            for y in 0..bh {
                let (row, at) = (y * bw..(y + 1) * bw, (by + y) * wide + bx);
                let ball = &p.ball[row.clone()];
                for c in 0..3 {
                    let out = self.lids[c][row.clone()].iter_mut();
                    for ((o, b), v) in out.zip(ball).zip(&p.rgb[c][at..at + bw]) {
                        *o += (255 - *b) as f32 * *v as f32 * (byte / 65535.0);
                    }
                }
                self.lids[3][row].iter_mut().zip(ball).for_each(|(o, b)| *o += (255 - *b) as f32 * byte);
            }
            let own = self.size.iris_at(gaze.0, gaze.1);
            // the same place on this picture's ball lies this much further, for every pixel
            let (dx, dy) = (own.0 - to.0, own.1 - to.1);
            let (ix, iy) = (dx.floor(), dy.floor());
            let (u, v) = (dx - ix, dy - iy);
            let (ix, iy) = (ix as i32, iy as i32);
            let (x0, x1) = ((-ix).max(0), (bw as i32 - 1 - ix).min(bw as i32));
            if x0 >= x1 {
                continue;
            }
            let long = (x1 - x0) as usize;
            for y in 0..bh as i32 {
                if y + iy < 0 || y + iy + 1 >= bh as i32 {
                    continue;
                }
                let to = y as usize * bw + x0 as usize;
                let [r, g, b, share, iris] = &mut self.moved;
                let out = (&mut r[to..to + long], &mut g[to..to + long], &mut b[to..to + long]);
                let (share, iris) = (&mut share[to..to + long], &mut iris[to..to + long]);
                for (d, e, f) in [(0, 0, (1.0 - u) * (1.0 - v)), (1, 0, u * (1.0 - v)), (0, 1, (1.0 - u) * v), (1, 1, u * v)] {
                    let (jx, jy) = ((x0 + ix) as usize + d, (y + iy) as usize + e);
                    let (k, q) = (jy * bw + jx, (by + jy) * wide + bx + jx);
                    let (whole, irises) = (&p.whole[k..k + long], &p.iris[k..k + long]);
                    let [r, g, b] = [0, 1, 2].map(|c: usize| &p.rgb[c][q..q + long]);
                    let f = w * f;
                    for i in 0..long {
                        let a = f * whole[i] as f32; // 0 where it is mixed with a lid or a lash
                        let c = a * (1.0 / 65535.0);
                        out.0[i] += c * r[i] as f32;
                        out.1[i] += c * g[i] as f32;
                        out.2[i] += c * b[i] as f32;
                        share[i] += a;
                        iris[i] += a * (1.0 / 255.0) * irises[i] as f32;
                    }
                }
            }
        }
        if free.is_none() {
            return;
        }
        for y in 0..bh {
            let (row, at) = (y * bw..(y + 1) * bw, (by + y) * wide + bx);
            let (ball, share, off) = (&self.ball[row.clone()], &self.moved[3][row.clone()], &self.lids[3][row.clone()]);
            // else the plain mean is right, or the ball is hidden in every picture
            let shown = |i: usize| ball[i] >= 0.004 && share[i] >= 0.02;
            let irises = self.iris[row.clone()].iter_mut().zip(&self.moved[4][row.clone()]).enumerate();
            for (i, (o, m)) in irises {
                *o = if shown(i) { ball[i] * m / share[i].max(0.02) } else { 0.0 };
            }
            for c in 0..3 {
                let (moved, lids) = (&self.moved[c][row.clone()], &self.lids[c][row.clone()]);
                let out = &mut self.s[c][at..at + bw];
                for i in 0..bw {
                    let lid = if off[i] > 0.004 { lids[i] / off[i].max(0.004) } else { 0.0 };
                    let v = ball[i] * moved[i] / share[i].max(0.02) + (1.0 - ball[i]) * lid;
                    out[i] = if shown(i) { v } else { out[i] };
                }
            }
        }
    }

    /// Another person, another light.
    fn recolour(&mut self, area: [usize; 4], at: (f32, f32, f32, f32), spans: &Spans) {
        let [bx, by, bw, bh] = area;
        let (wide, iris) = (self.size.w, IRIS / self.size.s());
        // what the light makes of it comes from the colours before it
        let old: Vec<(usize, usize, [f32; 3])> = if self.rings.is_empty() {
            vec![]
        } else {
            let of = |k: usize| (by + k / bw) * wide + bx + k % bw;
            let some = self.iris.iter().enumerate().filter(|(_, v)| **v > 0.003);
            some.map(|(k, _)| (k, of(k), [0, 1, 2].map(|c: usize| self.s[c][of(k)]))).collect()
        };
        if let Some(gain) = &self.gain {
            for (p, g) in self.s.iter_mut().zip(gain) {
                for (y, &(x0, x1)) in spans.iter().enumerate() {
                    for (v, g) in p[y * wide + x0..y * wide + x1].iter_mut().zip(&g[y * wide + x0..y * wide + x1]) {
                        *v *= g;
                    }
                }
            }
        }
        for (k, i_, px) in old {
            let (x, y) = ((i_ % wide) as f32 + 0.5, (i_ / wide) as f32 + 0.5);
            let d = ((x - at.0) / at.2).hypot((y - at.1) / at.3) / iris;
            let f = (d * 6.0 - 0.5).clamp(0.0, 4.999);
            let (i, f) = (f as usize, f.fract());
            for c in 0..3 {
                let ring = |r: &[[f32; 3]; 4]| px[0] * r[0][c] + px[1] * r[1][c] + px[2] * r[2][c] + 0.02 * r[3][c];
                let v = (ring(&self.rings[i]) * (1.0 - f) + ring(&self.rings[i + 1]) * f).max(0.0);
                let m = self.iris[k].min(1.0);
                self.s[c][i_] = self.s[c][i_] * (1.0 - m) + v * m;
            }
        }
        if self.look.0 == Person::Black {
            // the ball is black glass: only what it mirrors stays
            for k in 0..bw * bh {
                let (m, i) = (self.ball[k].min(1.0), (by + k / bw) * wide + bx + k % bw);
                if m > 0.003 {
                    let y: f32 = (0..3).map(|c| self.s[c][i] * LUMA[c]).sum();
                    // the white's soft light becomes a dim sheen, a glint stays a glint
                    let sheen = 0.035 * y + (y - 0.42).max(0.0) * 1.6;
                    for c in 0..3 {
                        self.s[c][i] = self.s[c][i] * (1.0 - m) + sheen * [0.92, 1.0, 1.08][c] * m;
                    }
                }
            }
        }
    }

    /// The tile for this frame, or the ball in it: 0xRRGGBB, the background plus the light the veil
    /// lets through. False: it is as it was, for the pictures are not there yet.
    pub fn shoot(&mut self, room: &Room, pack: &mut Pack, shot: &Shot, gaze: (f64, f64), part: Part) -> Result<bool, Error> {
        if self.seen.is_empty() {
            self.veil(room, shot.zoom, |_, _, _, _| 1.0);
        }
        let (gain, cast) = match self.look.1 {
            Light::Day => (1.0, [1.0, 1.0, 1.0]),
            Light::Night => (1.6, [1.09, 1.0, 0.87]),
            Light::Infrared => (0.41, [1.0, 1.0, 1.0]),
        };
        let gain = gain * shot.gain;
        let grey = self.look.1 == Light::Infrared;
        let near = match part {
            Part::All => None,
            Part::Ball => {
                let [x, y, w, h] = self.near(pack);
                Some(within(&room.pool(self.size).spans, [x, y, x + w, y + h]))
            }
        };
        let spans = near.as_ref().unwrap_or(&room.pool(self.size).spans);
        let same = part == Part::All && self.had.as_ref().is_some_and(|h| h.1 == gain && h.0.like(&shot.pose));
        if !same {
            let short = self.short;
            if self.mix(pack, &shot.pose, spans)? {
                self.recolour(half(pack.area(), self.size.step), self.size.iris_at(gaze.0, gaze.1), spans);
                wide!(self.expose(spans, part, gain, cast, grey));
                pack.count.1 += (short != self.short) as u64;
                self.had = (part == Part::All && short == self.short).then(|| (shot.pose.clone(), gain));
            } else {
                pack.count.2 += 1;
                if part == Part::Ball || self.made == 0 {
                    return Ok(false);
                }
            }
        }
        self.made += 1;
        pack.count.0 += 1;
        wide!(self.print(room, shot, grey, spans));
        Ok(true)
    }

    /// The soft lens, and a bloom around what is very bright: `s` -> `t`.
    #[inline(always)]
    fn expose(&mut self, spans: &Spans, part: Part, gain: f32, cast: [f32; 3], grey: bool) {
        let size = self.size;
        let Size { w: wide, h: high, .. } = size;
        let rows = |y: usize| y * wide + spans[y].0..y * wide + spans[y].1;
        if grey {
            let [r, g, b] = &mut self.s;
            for y in 0..high {
                for ((r, g), b) in r[rows(y)].iter_mut().zip(&mut g[rows(y)]).zip(&mut b[rows(y)]) {
                    let v = *r * 0.55 + *g * 0.35 + *b * 0.10;
                    (*r, *g, *b) = (v * 0.80, v, v * 0.92);
                }
            }
        }
        for c in 0..3 {
            let k = gain * cast[c] * [0.96, 1.0, 0.98][c];
            blur(size, &self.s[c], 0.7, spans, &mut self.t[c]);
            for y in 0..high {
                self.t[c][rows(y)].iter_mut().for_each(|v| *v *= k);
            }
        }
        let mut glare = if part == Part::All { [wide, high, 0, 0] } else { self.glare };
        for y in 0..high {
            let [r, g, b] = &self.t;
            let mut most = 0.0f32;
            for (((h, r), g), b) in self.hot[rows(y)].iter_mut().zip(&r[rows(y)]).zip(&g[rows(y)]).zip(&b[rows(y)]) {
                *h = (r.max(*g).max(*b) - 0.45).max(0.0);
                most = most.max(*h);
            }
            if most > 0.0 {
                let row = &self.hot[rows(y)];
                let bright = |v: &f32| *v > 0.0;
                let (a, b) = (row.iter().position(bright).unwrap_or(0), row.iter().rposition(bright).unwrap_or(0));
                let x = spans[y].0;
                glare = [glare[0].min(x + a), glare[1].min(y), glare[2].max(x + b + 1), glare[3].max(y + 1)];
            }
        }
        self.glare = glare;
        if glare[0] >= glare[2] {
            return;
        }
        let reach = within(spans, size.wider(glare, 8));
        blur(size, &self.hot, 2.5, &reach, &mut self.wide);
        for (y, &(x0, x1)) in reach.iter().enumerate() {
            let row = y * wide + x0..y * wide + x1;
            for p in &mut self.t {
                p[row.clone()].iter_mut().zip(&self.wide[row.clone()]).for_each(|(o, v)| *o += v * 0.25);
            }
        }
        halo(size, &self.hot, glare, spans, 0.375, &mut self.t);
    }

    /// The sensor's noise, then colour coarser than light, a little sharpening, deep blacks; and all of
    /// it on the background: `t` -> `tile`.
    #[inline(always)]
    fn print(&mut self, room: &Room, shot: &Shot, grey: bool, spans: &Spans) {
        let size = self.size;
        let wide = size.w;
        let mut rng = Rng::new(shot.frame ^ 0x5eed);
        let mut place = || (rng.randrange((NOISE - wide) as i32 + 1) as usize, rng.randrange(NOISE as i32) as usize);
        let from = [place(), place(), place(), place()];
        for (y, &(x0, x1)) in spans.iter().enumerate().filter(|(_, s)| s.0 < s.1) {
            let (n, at) = (x1 - x0, y * wide + x0);
            let row = at..at + n; // so the compiler sees that all of them are as long
            let [n0, n1, n2, n3] = [0, 1, 2, 3].map(|k: usize| row_of(&room.noise[k], (from[k].0 + x0, y + from[k].1), n));
            let [r, g, b] = [0, 1, 2].map(|c: usize| &self.t[c][row.clone()]);
            let (luma, red, blue) = (&mut self.luma[at..at + n], &mut self.red[at..at + n], &mut self.blue[at..at + n]);
            for i in 0..n {
                let l = (r[i] * LUMA[0] + g[i] * LUMA[1] + b[i] * LUMA[2]).max(0.0);
                let sigma = shot.grain * (l.sqrt() * 0.050 + 0.012 * (l / 0.02).min(1.0));
                let fine = n0[i] * 1.9;
                let px = |v: f32, n: f32| screen((v + sigma * (fine + 0.55 * 5.0 * n)).clamp(0.0, 1.0));
                let (r, g, b) = (px(r[i], n1[i]), px(g[i], n2[i]), px(b[i], n3[i]));
                let yy = r * LUMA[0] + g * LUMA[1] + b * LUMA[2];
                (luma[i], red[i], blue[i]) = (yy, r - yy, b - yy);
            }
        }
        blur(size, &self.luma, 1.1, spans, &mut self.soft[0]);
        blur(size, &self.red, 1.6, spans, &mut self.soft[1]);
        blur(size, &self.blue, 1.6, spans, &mut self.soft[2]);
        let sat = if grey { 1.0 } else { 0.60 };
        // on the background: faint light takes its hue, so there is no edge
        let bg: [f32; 3] = self.bg.channels().map(|v| to_linear(v as f32 / 255.0));
        let bg_luma: f32 = (0..3).map(|c| bg[c] * LUMA[c]).sum::<f32>().max(0.0012);
        let hue = bg.map(|v| (v + 0.0004) / (bg_luma + 0.0004));
        let shown = bg.map(screen);
        let own = self.bg.channels().map(|v| v as f32);
        let shift = place();
        for (y, &(x0, x1)) in spans.iter().enumerate().filter(|(_, s)| s.0 < s.1) {
            let (n, at) = (x1 - x0, y * wide + x0);
            let row = at..at + n; // so the compiler sees that all of them are as long
            let dither = row_of(&room.dither, (shift.0 + x0, y + shift.1), n);
            let [dull, red, blue] = [0, 1, 2].map(|k: usize| &self.soft[k][row.clone()]);
            let (luma, pass, seen) = (&self.luma[row.clone()], &self.pass[row.clone()], &self.seen[row.clone()]);
            let tile = &mut self.tile[at..at + n];
            for i in 0..n {
                let l = luma[i] + 0.8 * (luma[i] - dull[i]);
                let l = if l < 0.10 { l * l / 0.10 * 0.5 + l * 0.5 } else { l }.min(0.93);
                // weighted by LUMA the three differences make nothing
                let green = -(red[i] * LUMA[0] + blue[i] * LUMA[2]) * (1.0 / LUMA[1]);
                let a = [red[i], green, blue[i]].map(|d| linear((l + d * sat).clamp(0.0, 1.0)) * pass[i]);
                let lum = a[0] * LUMA[0] + a[1] * LUMA[1] + a[2] * LUMA[2];
                let k = smooth(lum / (6.0 * bg_luma));
                let mut px = 0;
                for c in 0..3 {
                    let v = bg[c] + (lum * hue[c] * (1.0 - k) + a[c] * k) * seen[i];
                    // light is only ever added: never a pixel darker than the background; and half a step
                    // up or down at random, or the faint rim would show its steps
                    let v = own[c] + (screen(v.min(1.0)) - shown[c]) * 255.0 + dither[i] + 0.5;
                    // SAFETY: a number from 0 to 255: max and min leave no NaN
                    px = px << 8 | unsafe { v.max(own[c]).min(255.0).to_int_unchecked::<i32>() };
                }
                tile[i] = px as u32;
            }
        }
    }
}

impl Pose {
    /// Nobody could tell them apart.
    fn like(&self, other: &Pose) -> bool {
        match (self, other) {
            (Pose::Stored(a), Pose::Stored(b)) => a == b,
            (Pose::Free(a, b, c), Pose::Free(d, e, f)) => (a - d).abs() < 0.04 && (b - e).abs() < 0.04 && (c - f).abs() < 0.004,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::hex;

    const N: usize = W * H;

    #[test]
    fn darkness_leaves_the_background_alone() {
        let (bg, room) = (hex("#0b0e14"), Room::new());
        let mut l = Lens::new(bg, FINE);
        let shot = |zoom| Shot { pose: Pose::Stored(vec![]), gain: 1.5, zoom, grain: 0.42, frame: 3 };
        let develop = |l: &mut Lens, zoom: f32| {
            l.veil(&room, zoom, |_, _, _, _| 1.0);
            let spans = &room.pool(FINE).spans;
            l.expose(spans, Part::All, 1.5, [1.0; 3], false);
            l.print(&room, &shot(zoom), false, spans);
        };
        for zoom in [0.8, 1.0, 1.3] {
            develop(&mut l, zoom);
            assert!(l.tile.iter().all(|p| *p == bg.0), "no light at zoom {zoom} is the background itself");
        }
        let far = |a: u32| Colour(a).channels().iter().zip(bg.channels()).map(|(a, b)| (a - b).abs()).max();
        // and the rim of the tile is the background itself, so it can be laid down without an edge
        l.s.iter_mut().for_each(|p| p.fill(0.5));
        develop(&mut l, 1.0);
        for (i, p) in l.tile.iter().enumerate() {
            let (x, y) = (i % W, i / W);
            if x == 0 || y == 0 || x == W - 1 || y == H - 1 {
                assert!(far(*p) <= Some(1));
            }
        }
        assert!(far(l.tile[N / 2 + W / 2]) > Some(100));
        for zoom in [0.8, 1.0, 1.3] {
            develop(&mut l, zoom);
            let darker = |p: u32| Colour(p).channels().iter().zip(bg.channels()).any(|(a, b)| *a < b);
            assert!(!l.tile.iter().any(|p| darker(*p)), "light only adds");
        }
    }

    #[test]
    fn the_fitted_curves_are_the_screen_s() {
        let exact = |v: f32| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        for i in 0..=20000 {
            let v = i as f32 / 20000.0;
            assert!((screen(v) - exact(v)).abs() * 255.0 < 0.11, "{v}");
            assert!((linear(v) - to_linear(v)).abs() <= 0.003 * to_linear(v).max(0.003), "{v}");
        }
    }

    #[test]
    fn the_ball_alone_is_as_in_the_whole_picture() {
        for size in [FINE, COARSE] {
            ball_alone(size);
        }
    }

    /// Half the pixels each way: the same eye, but for the finest hairs.
    #[test]
    fn a_coarse_eye_is_the_fine_one_with_fewer_pixels() {
        let room = Room::new();
        let mut pack = Pack::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/eyes-small.pack").as_ref()).unwrap();
        let bg = hex("#0b0e14");
        let mut shoot = |size: Size, yaw: f64| {
            let mut l = Lens::new(bg, size);
            let shot = Shot { pose: Pose::Free(yaw, -7.0, 0.0), gain: 1.5, zoom: 1.0, grain: 0.0, frame: 7 };
            assert!(l.shoot(&room, &mut pack, &shot, (yaw, -7.0), Part::All).unwrap());
            l
        };
        let (fine, coarse) = (shoot(FINE, -14.0), shoot(COARSE, -14.0));
        assert_eq!((coarse.size(), coarse.tile.len()), ((W / 2, H / 2), N / 4));
        let of = |t: &[u32], i: usize, c: usize| Colour(t[i]).channels()[c];
        // the mean difference, with the coarse one put `by` pixels aside
        let apart = |by: usize| {
            let (mut sum, mut n) = (0, 0);
            for y in 0..H / 2 {
                for x in 10..W / 2 - 10 {
                    let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| (2 * y + dy) * W + 2 * x + dx);
                    for c in 0..3 {
                        let mean = four.iter().map(|i| of(&fine.tile, *i, c)).sum::<i32>() / 4;
                        sum += (mean - of(&coarse.tile, y * (W / 2) + x + by, c)).abs();
                        n += 1;
                    }
                }
            }
            sum as f64 / n as f64
        };
        assert!(apart(0) < 1.5, "{}", apart(0));
        assert!(apart(0) < 0.6 * apart(1), "it stands where the fine one stands: {} {}", apart(0), apart(1));
    }

    fn ball_alone(size: Size) {
        let (wide, high) = (size.w, size.h);
        let room = Room::new();
        let mut pack = Pack::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/eyes-small.pack").as_ref()).unwrap();
        let shot = |yaw: f64, lid: f64| Shot { pose: Pose::Free(yaw, -7.0, lid), gain: 1.5, zoom: 1.0, grain: 0.42, frame: 7 };
        let (mut parts, mut whole) = (Lens::new(hex("#0b0e14"), size), Lens::new(hex("#0b0e14"), size));
        assert!(parts.shoot(&room, &mut pack, &shot(-14.0, 0.0), (-14.0, -7.0), Part::All).unwrap());
        assert!(parts.shoot(&room, &mut pack, &shot(-12.5, 0.02), (-12.5, -7.0), Part::Ball).unwrap());
        assert!(whole.shoot(&room, &mut pack, &shot(-12.5, 0.02), (-12.5, -7.0), Part::All).unwrap());
        let [x0, y0, w, h] = parts.near(&pack);
        let far = |i: usize| {
            let (a, b) = (Colour(parts.tile[i]).channels(), Colour(whole.tile[i]).channels());
            (0..3).map(|c| (a[c] - b[c]).abs()).max().unwrap()
        };
        for y in 0..high {
            for x in 0..wide {
                let inside = (x0 + 4..x0 + w - 4).contains(&x) && (y0 + 4..y0 + h - 4).contains(&y);
                // around it lies the skin, which hardly moves with the gaze
                assert!(far(y * wide + x) <= if inside { 2 } else { 24 }, "{size:?} {x} {y}: {}", far(y * wide + x));
            }
        }
        assert!(parts.tile.iter().any(|p| *p != 0x0b0e14));
    }

    #[test]
    fn a_blur_keeps_the_sum_and_the_middle() {
        // the wide one, done on few pixels, is the exact one but for some hundredths of its light
        let light = |x: usize, y: usize| if (200..230).contains(&x) && (140..147).contains(&y) { 1.0f32 } else { 0.0 };
        let a: Vec<f32> = (0..N).map(|i| light(i % W, i / W)).collect();
        let mut all = planes(N);
        halo(FINE, &a, [200, 140, 230, 147], &vec![(0, W); H], 1.0, &mut all);
        let k = |d: usize| (-0.5 * (d as f32 / 9.0).powi(2)).exp() / (9.0 * std::f32::consts::TAU.sqrt());
        for (x, y) in [(215, 143), (215, 160), (240, 150), (190, 130), (170, 143)] {
            let over = |r: std::ops::Range<usize>, at: usize| r.map(|p| k(p.abs_diff(at))).sum::<f32>();
            let exact = over(200..230, x) * over(140..147, y);
            assert!((all[0][y * W + x] - exact).abs() < 0.03 * 0.45, "{x} {y}: {} {exact}", all[0][y * W + x]);
        }
        let mut a = vec![0.0; N];
        a[N / 2 + W / 2] = 1.0;
        let mut out = vec![0.0; N];
        blur(FINE, &a, 2.5, &vec![(0, W); H], &mut out);
        assert!((out.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        assert_eq!(out.iter().cloned().fold(0.0, f32::max), out[N / 2 + W / 2]);
    }
}
