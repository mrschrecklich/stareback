//! The weird part: scenes that a director picks now and then, a swarm of small eyes, moods, and
//! facts about the person at the PC (invented unless they switched counting on).
//!
//! `engine::Engine` is what the renderer talks to. Nothing in this module touches the window, so
//! all of it is tested without a screen. With weirdness off, one eye and the default views, the
//! renderer makes no Engine at all.
pub mod draw;
pub mod engine;
pub mod facts;
pub mod scene;
pub mod scenes_core;
pub mod scenes_eyes;
pub mod scenes_films;
pub mod scenes_games;
pub mod scenes_glitch;
pub mod scenes_internet;
pub mod scenes_long;
pub mod scenes_memes;
pub mod scenes_narrator;
pub mod scenes_real;
pub mod scenes_you;
pub mod senses;
pub mod state;
pub mod swarm;
pub mod usage;
pub mod watch;

pub const LEVELS: &[&str] = &["off", "subtle", "odd", "haunted", "unhinged"];
pub const TONES: &[&str] = &["mixed", "creepy", "sarcastic", "chaos", "narrator"];
pub const EYES: &[&str] = &["one", "few", "thousand", "growing", "random"];
pub const PACKS: &[&str] = &["spongebob", "films", "memes", "music", "games", "childhood", "internet"];
pub const FACTS: &[&str] = &["mixed", "true", "invented"];
pub const WATCH: &[&str] = &["off", "basic", "full"];
pub const REAL_COLOURS: &[&str] = &["auto", "amber", "blue", "dark", "black"];
pub const REAL_LIGHTS: &[&str] = &["auto", "day", "night", "infrared"];

/// Every scene module: its name and its scenes.
#[allow(clippy::type_complexity)]
pub const MODULES: &[(&str, fn() -> Vec<Box<dyn scene::Scene>>)] = &[
    ("scenes_core", scenes_core::scenes),
    ("scenes_eyes", scenes_eyes::scenes),
    ("scenes_films", scenes_films::scenes),
    ("scenes_games", scenes_games::scenes),
    ("scenes_glitch", scenes_glitch::scenes),
    ("scenes_internet", scenes_internet::scenes),
    ("scenes_long", scenes_long::scenes),
    ("scenes_memes", scenes_memes::scenes),
    ("scenes_narrator", scenes_narrator::scenes),
    ("scenes_real", scenes_real::scenes),
    ("scenes_you", scenes_you::scenes),
];
