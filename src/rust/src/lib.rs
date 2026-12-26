//! stareback: fastfetch's system info and an eye that follows the cursor, as an animated desktop
//! background. The settings window is a Python program of its own, in ../stareback.
pub mod config;
pub mod control;
pub mod cover;
pub mod display;
pub mod eye;
pub mod font;
pub mod grid;
pub mod livestats;
pub mod morph;
pub mod paint;
pub mod real;
pub mod render;
pub mod rng;
pub mod schedule;
pub mod screen;
pub mod sysinfo;
pub mod views;
pub mod wake;
pub mod weird;

/// The program's name in messages, the pidfile and the lock.
pub const NAME: &str = "stareback";

/// A line on stderr. Unlike `eprintln!` it does not panic when nobody reads stderr any more.
#[macro_export]
macro_rules! say {
    ($($arg:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{}: {}", $crate::NAME, format_args!($($arg)*));
    }};
}
