//! Notices things: a break ending, a long load finishing, a crash, a circled eye. Turns samples
//! into named events that scenes wait for. Time and samples are passed in.
use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};

use crate::schedule::Wall;

pub type Event = &'static str;

const AWAY: f64 = 600.0; // a break worth mentioning
const ALERT: f64 = 240.0; // still long enough to be startled

/// When the newest report of Ubuntu's apport was written; 0 without one.
pub fn newest_crash() -> f64 {
    let files = std::fs::read_dir("/var/crash").into_iter().flatten().flatten();
    files
        .filter(|e| e.file_name().to_string_lossy().ends_with(".crash"))
        .filter_map(|e| e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .fold(0.0, f64::max)
}

pub struct Senses {
    crash_time: fn() -> f64,
    crash: f64,
    pos: Option<(f64, f64)>,
    active_at: Option<f64>,
    pub away: f64,
    trail: VecDeque<(f64, f64)>, // (t, angle around the eye)
    corners: [Option<f64>; 4],
    loaded_for: f64,
    last_second: Option<f64>,
    full: bool,
    minute: Option<(i32, i32)>,
    metres: f64, // pointer travel since last asked
    pub events: Vec<Event>,
}

impl Senses {
    pub fn new(crash_time: fn() -> f64) -> Senses {
        Senses {
            crash_time,
            crash: crash_time(),
            pos: None,
            active_at: None,
            away: 0.0,
            trail: VecDeque::new(),
            corners: [None; 4],
            loaded_for: 0.0,
            last_second: None,
            full: false,
            minute: None,
            metres: 0.0,
            events: vec![],
        }
    }

    pub fn idle(&self, now: f64) -> f64 {
        self.active_at.map_or(0.0, |at| (now - at).max(0.0))
    }

    pub fn active(&mut self, now: f64) {
        if let Some(at) = self.active_at {
            let rest = now - at;
            if rest >= AWAY {
                self.away = rest;
                self.events.push("return");
            } else if rest >= ALERT {
                self.events.push("alert");
            }
        }
        self.active_at = Some(now);
    }

    /// The cursor, the eye's centre and the monitor's size, all in pixels.
    pub fn pointer(&mut self, now: f64, at: (f64, f64), eye: (f64, f64), size: (f64, f64)) {
        let Some(old) = self.pos.replace(at) else {
            self.active_at = Some(now);
            return;
        };
        if old == at {
            return;
        }
        self.metres += (at.0 - old.0).hypot(at.1 - old.1) * 0.0254 / 96.0;
        self.active(now);
        let (dx, dy) = (at.0 - eye.0, at.1 - eye.1);
        let d = dx.hypot(dy);
        if 30.0 < d && d < 900.0 {
            if self.trail.len() == 400 {
                self.trail.pop_front();
            }
            self.trail.push_back((now, dy.atan2(dx)));
            if self.turns(now) >= 3.0 {
                self.trail.clear();
                self.events.push("circled");
            }
        }
        let corners = [(0.0, 0.0), (size.0, 0.0), (0.0, size.1), size];
        for (seen, c) in self.corners.iter_mut().zip(corners) {
            if (at.0 - c.0).abs() < 40.0 && (at.1 - c.1).abs() < 40.0 {
                *seen = Some(now);
            }
        }
        if self.corners.iter().all(|c| c.is_some_and(|t| now - t < 20.0)) {
            self.corners = [None; 4];
            self.events.push("corners");
        }
    }

    fn turns(&self, now: f64) -> f64 {
        let recent = self.trail.iter().filter(|(t, _)| now - t < 8.0).map(|(_, a)| *a);
        let next = recent.clone().skip(1);
        let total: f64 = recent.zip(next).map(|(a, b)| (b - a + PI).rem_euclid(TAU) - PI).sum();
        total.abs() / TAU
    }

    pub fn second(&mut self, now: f64, wall: &Wall, cpu: f64, mem: f64) {
        let dt = self.last_second.map_or(0.0, |last| (now - last).min(5.0));
        self.last_second = Some(now);
        if cpu >= 70.0 {
            self.loaded_for += dt;
        } else if cpu < 35.0 {
            if self.loaded_for >= 120.0 {
                self.events.push("load_done");
            }
            self.loaded_for = 0.0;
        }
        if mem >= 0.95 && !self.full {
            self.events.push("memory_full");
        }
        self.full = mem >= if self.full { 0.90 } else { 0.95 };
        let minute = Some((wall.hour, wall.minute));
        if minute != self.minute {
            if self.minute.is_some() && minute == Some((0, 0)) {
                self.events.push("midnight");
            }
            let crash = (self.crash_time)();
            if crash > self.crash {
                self.events.push("crash");
                self.crash = crash;
            }
            self.minute = minute;
        }
    }

    pub fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn take_metres(&mut self) -> f64 {
        std::mem::take(&mut self.metres)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Date;

    const EYE: (f64, f64) = (500.0, 500.0);
    const SIZE: (f64, f64) = (1000.0, 1000.0);

    #[test]
    fn breaks_circles_and_corners_are_noticed() {
        let mut s = Senses::new(|| 0.0);
        s.pointer(0.0, (1.0, 1.0), EYE, SIZE);
        s.pointer(300.0, (2.0, 1.0), EYE, SIZE);
        s.pointer(1000.0, (3.0, 1.0), EYE, SIZE);
        assert_eq!((s.take(), s.away), (vec!["alert", "return"], 700.0));
        for k in 0..80 {
            let a = k as f64 * 0.3;
            s.pointer(1000.0 + k as f64 * 0.05, (500.0 + 200.0 * a.cos(), 500.0 + 200.0 * a.sin()), EYE, SIZE);
        }
        assert_eq!(s.take(), ["circled"]);
        for (k, p) in [(0.0, 0.0), (1000.0, 0.0), (0.0, 999.0), (1000.0, 1000.0)].into_iter().enumerate() {
            s.pointer(1010.0 + k as f64, p, EYE, SIZE);
        }
        assert_eq!(s.take(), ["corners"]);
        assert!(s.take_metres() > 1.0 && s.take_metres() == 0.0);
    }

    #[test]
    fn load_memory_and_midnight_are_noticed() {
        let mut s = Senses::new(|| 0.0);
        let mut wall = Wall::new(Date::parse("2026-12-31").unwrap(), 23, 57, 30);
        for k in 0..125 {
            s.second(k as f64, &wall, 90.0, 0.96);
            wall = wall.plus(1.0);
        }
        s.second(125.0, &wall, 5.0, 0.93);
        s.second(126.0, &wall.plus(30.0), 5.0, 0.96);
        assert_eq!(s.take(), ["memory_full", "load_done", "midnight"]);
    }
}
