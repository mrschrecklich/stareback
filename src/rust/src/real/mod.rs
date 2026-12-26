//! The realistic eye the big character eye sometimes turns into.
//!
//! Its pictures were rendered ahead of time and lie in one file (`pack`). `gaze` moves it like a
//! living eye, `lens` turns pictures into a tile of light on the background, `turn` tells how the
//! characters give way to it and take it back. Without the file it never comes.
pub mod gaze;
pub mod lens;
pub mod pack;
pub mod turn;

/// 0 below `a`, 1 above `b`, soft between.
pub fn soft(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Key values (time, value) with soft ways between them.
pub fn keys(t: f64, points: &[(f64, f64)]) -> f64 {
    let mut v = points[0].1;
    for w in points.windows(2) {
        if t >= w[0].0 {
            v = w[0].1 + (w[1].1 - w[0].1) * soft(w[0].0, w[1].0, t);
        }
    }
    v
}
