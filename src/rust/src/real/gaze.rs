//! How the real eye moves: it follows the cursor on the character eye's spring, so it glides; when
//! nothing moves it looks at you, with the small jumps and the unrest of a living eye, and it
//! blinks as a filmed one does. (A living eye also follows in jumps, and stands still between
//! them. On a screen that looks like lost frames.)
//! Degrees; to the right and up are positive.
use super::soft;
use crate::eye::Spring;
use crate::rng::Rng;

const HZ: f64 = 240.0;
const NEAR: f64 = 4.0; // degrees: only so far does it jump

type Jump = (f64, (f64, f64), (f64, f64), f64); // since when, from, to, how long

pub struct Gaze {
    pub at: (f64, f64),
    pub blink: f64, // 0 open .. 1 shut
    pub tremble: f64, // a small unrest of the lids
    way: (Spring, Spring),
    want: (f64, f64),
    jump: Option<Jump>,
    free: f64, // no new jump before
    last: (f64, f64),
    rest: f64,
    near: (f64, f64), // where on you it looks
    swap: f64,
    t: f64,
    blink_at: f64,
    pace: f64, // how slow this blink is
    drift: [f64; 2],
    drift_at: f64,
    rng: Rng,
}

impl Gaze {
    pub fn new(t: f64, at: (f64, f64), seed: u64) -> Gaze {
        let mut rng = Rng::new(seed);
        let blink_at = t + rng.uniform(2.0, 4.5);
        Gaze {
            at,
            blink: 0.0,
            tremble: 0.0,
            way: Default::default(),
            want: at,
            jump: None,
            free: 0.0,
            last: (f64::NAN, 0.0),
            rest: 0.0,
            near: (0.0, 0.0),
            swap: 0.0,
            t,
            blink_at,
            pace: 1.0,
            drift: [0.0; 2],
            drift_at: t,
            rng,
        }
    }

    /// Where it will look in `s` seconds if the cursor stays where it is.
    pub fn ahead(&self, s: f64) -> (f64, f64) {
        let mut way = self.way;
        (way.0.pos, way.1.pos) = self.at;
        way.0.step(self.want.0, s);
        way.1.step(self.want.1, s);
        (way.0.pos, way.1.pos)
    }

    /// Degrees a second.
    pub fn speed(&self) -> f64 {
        self.way.0.vel.hypot(self.way.1.vel)
    }

    /// It blinks, or is about to.
    pub fn blinks(&self) -> bool {
        self.t > self.blink_at - 0.4
    }

    /// Look there from now on, without a way.
    pub fn put(&mut self, at: (f64, f64)) {
        self.at = at;
        self.jump = None;
        self.want = at;
        (self.way.0.vel, self.way.1.vel) = (0.0, 0.0);
    }

    /// Up to time `t`, with the cursor `dx`, `dy` pixels from the eye's centre and a blink's curve.
    pub fn follow(&mut self, t: f64, (dx, dy): (f64, f64), curve: &[f64]) {
        if t - self.t > 0.5 {
            self.t = t - 0.5; // the wallpaper stood still meanwhile
        }
        while self.t < t {
            // the last step ends at `t`: with whole ones the frames would be 3 or 4 steps apart by turns
            let dt = (t - self.t).min(1.0 / HZ);
            self.t = if t - self.t <= 1.0 / HZ { t } else { self.t + dt };
            self.rest = if (dx, dy) == self.last { self.rest + dt } else { 0.0 };
            self.last = (dx, dy);
            let mut want = aim(dx, dy);
            if self.rest > 0.85 {
                if self.t > self.swap {
                    let on = *self.rng.choice(&[(-1.5, 0.7), (1.6, 0.8), (0.2, -1.9), (-0.3, 0.3), (1.2, 0.2)]);
                    self.near = (on.0 + self.rng.uniform(-0.4, 0.4), on.1 + self.rng.uniform(-0.4, 0.4));
                    self.swap = self.t + self.rng.uniform(0.35, 1.15);
                }
                want = self.near;
            }
            self.step(want, dt);
        }
        self.lids(curve);
    }

    fn step(&mut self, want: (f64, f64), dt: f64) {
        self.want = want;
        let far = (want.0 - self.at.0).hypot(want.1 - self.at.1);
        if self.rest == 0.0 {
            self.jump = None;
        }
        if let Some((t0, a, b, long)) = self.jump {
            let k = soft(t0, t0 + long, self.t);
            self.at = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
            if self.t >= t0 + long {
                self.jump = None;
                self.free = self.t + 0.13;
            }
            return;
        }
        if self.rest > 0.85 && far < NEAR {
            // it looks at you, now here, now there
            (self.way.0.vel, self.way.1.vel) = (self.way.0.vel * (1.0 - 14.5 * dt), self.way.1.vel * (1.0 - 14.5 * dt));
            self.at = (self.at.0 + self.way.0.vel * dt, self.at.1 + self.way.1.vel * dt);
            if self.t > self.free && far > 0.45 && self.speed() < 3.0 {
                let k = self.rng.uniform(0.92, 0.99);
                let to = (self.at.0 + (want.0 - self.at.0) * k, self.at.1 + (want.1 - self.at.1) * k);
                self.jump = Some((self.t, self.at, to, 0.021 + 0.0022 * far));
            }
        } else {
            (self.way.0.pos, self.way.1.pos) = self.at;
            self.way.0.step(want.0, dt);
            self.way.1.step(want.1, dt);
            self.at = (self.way.0.pos, self.way.1.pos);
        }
        for p in [&mut self.at.0, &mut self.at.1] {
            *p += self.rng.uniform(-0.0104, 0.0104);
        }
    }

    fn lids(&mut self, curve: &[f64]) {
        let k = (self.t - self.blink_at) / self.pace / 0.0125;
        self.blink = 0.0;
        if k >= 0.0 {
            let i = k as usize;
            if i + 1 < curve.len() {
                self.blink = curve[i] + (curve[i + 1] - curve[i]) * (k - i as f64);
            } else {
                self.blink_at = self.t + self.rng.uniform(2.2, 6.0);
                self.pace = self.rng.uniform(0.85, 1.25);
            }
        }
        // two slow random walks pulled back to 0
        self.drift_at = self.drift_at.max(self.t - 0.5);
        while self.t - self.drift_at > 0.02 {
            self.drift_at += 1.0 / 30.0;
            for d in &mut self.drift {
                *d = *d * 0.93 + self.rng.uniform(-0.35, 0.35);
            }
        }
        self.tremble = 0.012 * self.drift[0].clamp(-2.0, 2.0) * if self.blink < 0.02 { 1.0 } else { 0.0 };
    }
}

/// Where the eye looks for a cursor `dx`, `dy` pixels (right, down) from its centre.
pub fn aim(dx: f64, dy: f64) -> (f64, f64) {
    let (yaw, pitch, _) = crate::eye::Eye::aim(dx, dy);
    (yaw.to_degrees(), -pitch.to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURVE: [f64; 5] = [0.0, 0.6, 1.0, 0.4, 0.0];

    #[test]
    fn it_follows_and_then_looks_at_you() {
        let mut g = Gaze::new(0.0, (0.0, 0.0), 1);
        for k in 0..18 {
            g.follow(k as f64 / 30.0, (800.0, -400.0), &CURVE);
        }
        let want = aim(800.0, -400.0);
        assert!(want.0 > 20.0 && want.1 > 10.0, "right and up are positive");
        assert!((g.at.0 - want.0).hypot(g.at.1 - want.1) < 3.0, "{:?} {want:?}", g.at);
        for k in 18..90 {
            g.follow(k as f64 / 30.0, (800.0, -400.0), &CURVE);
        }
        assert!(g.at.0.hypot(g.at.1) < 5.0, "{:?}", g.at);
    }

    /// It glides: no frame in which it stands still while the cursor moves, and none that skips.
    #[test]
    fn it_glides_after_a_fast_cursor() {
        for fps in [60.0, 72.0] {
            let mut g = Gaze::new(0.0, (0.0, 0.0), 3);
            let (mut last, mut speed) = (g.at, None::<f64>);
            for k in 1..(6.0 * fps) as usize {
                let t = k as f64 / fps;
                g.follow(t, (900.0 * (t * 6.0).sin(), 250.0 * (t * 4.0).cos()), &CURVE);
                let now = ((g.at.0 - last.0) * fps, (g.at.1 - last.1) * fps);
                assert!(now.0.abs() < 170.0, "{t}: {} degrees a second", now.0);
                // from frame to frame the speed changes by little: an even movement
                if let Some(old) = speed.filter(|_| t > 0.5) {
                    assert!((now.0 - old).abs() < 25.0, "{t}: from {old} to {} degrees a second", now.0);
                }
                (last, speed) = (g.at, Some(now.0));
            }
        }
    }

    #[test]
    fn it_turns_no_faster_than_an_eye_and_blinks() {
        let mut g = Gaze::new(0.0, (0.0, 0.0), 2);
        let (mut fastest, mut blinks, mut was) = (0.0f64, 0, false);
        for k in 0..30 * 60 {
            let before = g.at;
            let side = if k / 45 % 2 == 0 { 1500.0 } else { -1500.0 };
            g.follow(k as f64 / 30.0, (side, 0.0), &CURVE);
            fastest = fastest.max((g.at.0 - before.0).abs() * 30.0);
            blinks += (g.blink > 0.3 && !was) as i32;
            was = g.blink > 0.3;
        }
        assert!((100.0..400.0).contains(&fastest), "{fastest} degrees a second");
        assert!((8..40).contains(&blinks), "{blinks}");
    }
}
