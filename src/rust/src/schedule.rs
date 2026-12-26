//! When to switch views and when to wake up: the renderer's timing, kept pure for tests. And the
//! local time, with the few parts of Python's datetime the program uses.
//!
//! Cost rule: the window is redrawn at the frame rate only while cells scramble. A settled view
//! sleeps until the next data tick (once a second, on the wall-clock second so the clock is exact).
use std::time::{SystemTime, UNIX_EPOCH};

const MARGIN: f64 = 0.005; // wake this long after the second turns, never before it

#[derive(Clone, Copy, Debug)]
pub struct Schedule {
    pub period: f64, // seconds per view
    pub fps: f64,    // frame rate while something scrambles
    pub count: usize, // number of views
}

impl Schedule {
    /// Index of the view shown `t` seconds after start.
    pub fn view_at(&self, t: f64) -> usize {
        ((t / self.period).floor() as i64).rem_euclid(self.count.max(1) as i64) as usize
    }

    /// Monotonic time of the next data tick, from the two clocks read together: a few ms after
    /// the next wall-clock second (waking early would show the old second again and skip one).
    pub fn data_due(mono: f64, wall: f64) -> f64 {
        mono + (1.0 - wall.rem_euclid(1.0)) + MARGIN
    }
}

/// Seconds on the monotonic clock.
pub fn mono() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid timespec to write to
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9
}

/// Processor time this program has used, in seconds.
pub fn process_time() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid timespec to write to
    unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
    ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9
}

/// Seconds since 1970.
pub fn unix_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// A calendar day.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Date {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

impl Date {
    /// `2026-12-25`; None if it is not a day.
    pub fn parse(s: &str) -> Option<Date> {
        let mut it = s.split('-');
        let mut next = |n: usize| it.next().filter(|p| p.len() == n).and_then(|p| p.parse::<i32>().ok());
        let d = Date { year: next(4)?, month: next(2)?, day: next(2)? };
        (it.next().is_none() && Date::from_days(d.days()) == d).then_some(d)
    }

    /// Days since 1970-01-01 (the usual civil-calendar sum, with March as the first month).
    pub fn days(self) -> i64 {
        let y = (self.year - (self.month <= 2) as i32) as i64;
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = (self.month as i64 + 9) % 12;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + self.day as i64 - 1;
        era * 146097 + doe - 719468
    }

    pub fn from_days(days: i64) -> Date {
        let z = days + 719468;
        let doe = z.rem_euclid(146097);
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + z.div_euclid(146097) * 400 + (month <= 2) as i64;
        Date { year: year as i32, month: month as i32, day: (doy - (153 * mp + 2) / 5 + 1) as i32 }
    }

    /// 0 on a Monday.
    pub fn weekday(self) -> i32 {
        (self.days() + 3).rem_euclid(7) as i32
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
    "November", "December",
];

/// A local time of day on a date.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wall {
    pub date: Date,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
    pub timestamp: f64,
}

impl Wall {
    /// The local time to display for a tick at `wall`, rounded to the nearest second, so a tick
    /// that lands a little early or late still shows the second it belongs to.
    pub fn at(wall: f64) -> Wall {
        let secs = wall.round_ties_even() as libc::time_t;
        // SAFETY: an all-zero tm is a valid value, and localtime_r only writes to it
        let tm = unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&secs, &mut tm);
            tm
        };
        let date = Date { year: tm.tm_year + 1900, month: tm.tm_mon + 1, day: tm.tm_mday };
        Wall { date, hour: tm.tm_hour, minute: tm.tm_min, second: tm.tm_sec, timestamp: secs as f64 }
    }

    /// A given time, for tests: its timestamp takes it as UTC.
    pub fn new(date: Date, hour: i32, minute: i32, second: i32) -> Wall {
        let day = (hour * 3600 + minute * 60 + second) as f64;
        Wall { date, hour, minute, second, timestamp: date.days() as f64 * 86400.0 + day }
    }

    /// `seconds` later, for tests; days follow.
    pub fn plus(self, seconds: f64) -> Wall {
        let all = self.date.days() * 86400 + (self.hour * 3600 + self.minute * 60 + self.second) as i64;
        let t = all + seconds as i64;
        let s = t.rem_euclid(86400) as i32;
        let date = Date::from_days(t.div_euclid(86400));
        Wall { timestamp: self.timestamp + seconds, ..Wall::new(date, s / 3600, s / 60 % 60, s % 60) }
    }

    pub fn weekday(&self) -> i32 {
        self.date.weekday()
    }

    /// Python's strftime for %H %-H %M %S %A %B %d %-d %m %Y; names in English, as there.
    pub fn strftime(&self, format: &str) -> String {
        let mut out = String::new();
        let mut it = format.chars();
        while let Some(ch) = it.next() {
            if ch != '%' {
                out.push(ch);
                continue;
            }
            let mut k = it.next();
            let bare = k == Some('-');
            if bare {
                k = it.next();
            }
            let n = match k {
                Some('H') => self.hour,
                Some('M') => self.minute,
                Some('S') => self.second,
                Some('d') => self.date.day,
                Some('m') => self.date.month,
                Some('Y') => self.date.year,
                Some('A') => {
                    out.push_str(DAYS[self.weekday() as usize]);
                    continue;
                }
                Some('B') => {
                    out.push_str(MONTHS[(self.date.month - 1) as usize]);
                    continue;
                }
                other => {
                    out.extend(other);
                    continue;
                }
            };
            out.push_str(&if bare { n.to_string() } else { format!("{n:02}") });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_rotate_and_ticks_land_just_after_the_second() {
        let s = Schedule { period: 60.0, fps: 30.0, count: 3 };
        assert_eq!([0.0, 59.9, 60.0, 185.0].map(|t| s.view_at(t)), [0, 0, 1, 0]);
        assert!((Schedule::data_due(100.0, 7.25) - 100.755).abs() < 1e-9);
    }

    #[test]
    fn days_add_up() {
        let d = Date::parse("2026-12-25").unwrap();
        assert_eq!((d.weekday(), d.to_string()), (4, "2026-12-25".into()));
        assert_eq!(Date::parse("1970-01-01").unwrap().days(), 0);
        assert!(Date::parse("2026-02-30").is_none() && Date::parse("x").is_none());
        for n in (-200000..200000).step_by(97) {
            assert_eq!(Date::from_days(n).days(), n);
        }
        let w = Wall::new(d, 23, 59, 58);
        assert_eq!(w.strftime("%A, %d %B %Y %-H.%M:%S"), "Friday, 25 December 2026 23.59:58");
        let n = w.plus(3.0);
        assert_eq!((n.date.day, n.hour, n.second, n.timestamp - w.timestamp), (26, 0, 1, 3.0));
    }
}
