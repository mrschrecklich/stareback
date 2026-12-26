//! stareback: fastfetch's system info as an animated X11 desktop background on one monitor.
//!
//! Settings come from ~/.config/stareback/config.ini (edit them with stareback-settings);
//! the options override them for one run.
use std::path::PathBuf;
use std::process::ExitCode;

use stareback::config::{self, Config};
use stareback::paint;
use stareback::render::{Background, Extra};
use stareback::weird::{engine, watch, LEVELS};
use stareback::{control, display, NAME};

/// The settings an option of the same name can override (`-` for `_`).
const OPTIONS: &[&str] = &[
    "monitor", "period", "fps", "font_size", "font", "bg", "accent", "fastfetch", "logo", "structure",
    "info_refresh", "eye_fps", "weirdness", "tone", "eyes", "facts", "watch",
    "real_colour", "real_light",
];
/// (option, its value's name or "", help)
const OTHERS: &[(&str, &str, &str)] = &[
    ("help", "", "show this and exit"),
    ("config", "FILE", "settings file"),
    ("view", "VIEW", "show only this view; repeat for several: card, hardware, stats, you"),
    ("eye", "", "the eye that follows the cursor"),
    ("no-eye", "", "the distro logo instead of the eye"),
    ("scene", "NAME", "play this one scene over and over, whatever the settings say"),
    ("list-scenes", "", "list every scene and exit"),
    ("duration", "SECONDS", "quit after this many seconds"),
    ("stop", "", "stop the running instance and exit"),
    ("replace", "", "stop a running instance first, then start (what the settings use)"),
    ("simulate-pointer", "", ""),
];

/// The options given, by name, each with its value ("" if it takes none).
fn split(args: &[String]) -> Result<Vec<(String, String)>, String> {
    let own = OPTIONS.iter().map(|o| (o.replace('_', "-"), true));
    let all: Vec<(String, bool)> = own.chain(OTHERS.iter().map(|o| (o.0.to_string(), !o.1.is_empty()))).collect();
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "-h" {
            out.push(("help".into(), String::new()));
            continue;
        }
        let body = arg.strip_prefix("--").ok_or_else(|| format!("unrecognized arguments: {arg}"))?;
        let (name, given) = body.split_once('=').map_or((body, None), |(n, v)| (n, Some(v.to_string())));
        // an exact name, or the start of only one, as argparse takes them
        let exact: Vec<_> = all.iter().filter(|o| o.0 == name).collect();
        let near: Vec<_> = all.iter().filter(|o| o.0.starts_with(name)).collect();
        let (name, takes) = match (&exact[..], &near[..]) {
            ([one], _) | ([], [one]) => (*one).clone(),
            ([], []) => return Err(format!("unrecognized arguments: {arg}")),
            _ => return Err(format!("ambiguous option: {arg}")),
        };
        let value = match (takes, given) {
            (true, Some(v)) => v,
            (true, None) => {
                let v = it.next().filter(|v| !v.starts_with("--"));
                v.ok_or_else(|| format!("argument --{name}: expected one argument"))?.clone()
            }
            (false, Some(v)) => return Err(format!("argument --{name}: ignored explicit argument '{v}'")),
            (false, None) => String::new(),
        };
        out.push((name, value));
    }
    Ok(out)
}

/// What the options that are no settings say.
#[derive(Default)]
struct Asked {
    extra: Extra,
    scene: Option<String>,
    list_scenes: bool,
    stop: bool,
    replace: bool,
    help: bool,
}

fn apply(given: &[(String, String)], cfg: &mut Config) -> Result<Asked, String> {
    let mut a = Asked::default();
    let mut shown = Vec::new();
    for (name, value) in given {
        let wrong = |e: String| format!("argument --{name}: {}: {e}", config::quoted(value));
        match name.as_str() {
            "help" => a.help = true,
            "config" => {}
            "view" => match config::VIEWS.iter().find(|v| *v == value) {
                Some(v) => shown.push(*v),
                None => return Err(wrong(format!("choose from {}", config::VIEWS.join(", ")))),
            },
            "eye" => cfg.eye = true,
            "no-eye" => cfg.eye = false,
            "scene" => a.scene = Some(value.clone()),
            "list-scenes" => a.list_scenes = true,
            "duration" => {
                let v = value.parse().ok().filter(|v: &f64| *v > 0.0 && v.is_finite());
                a.extra.duration = Some(v.ok_or_else(|| wrong("must be a number above zero".into()))?);
            }
            "stop" => a.stop = true,
            "replace" => a.replace = true,
            "simulate-pointer" => a.extra.simulate_pointer = true,
            _ => cfg.set(&name.replace('-', "_"), value).map_err(wrong)?,
        }
    }
    if !shown.is_empty() {
        cfg.views = shown;
    }
    Ok(a)
}

fn help() {
    println!("usage: {NAME} [options]\n");
    println!("fastfetch's system info as an animated X11 desktop background on one monitor.\n");
    println!("Settings come from ~/.config/stareback/config.ini (edit them with stareback-settings);");
    println!("the options below override them for one run.\n\noptions:");
    let own = OPTIONS.iter().map(|o| {
        let help = config::FIELDS.iter().find(|f| f.0 == *o).map_or("", |f| f.2);
        (format!("{} {}", o.replace('_', "-"), o.to_uppercase()), help)
    });
    let others = OTHERS.iter().map(|o| (format!("{} {}", o.0, o.1), o.2));
    for (option, help) in others.chain(own).filter(|o| !o.1.is_empty()) {
        println!("  --{option:<28} {help}");
    }
}

fn list_scenes() {
    let all = engine::load_scenes();
    let mut metas: Vec<_> = all.iter().map(|s| s.meta()).collect();
    metas.sort_by_key(|m| (m.pack, m.name));
    for m in metas {
        let pack = if m.pack.is_empty() { "-" } else { m.pack };
        println!("{:<20} {pack:<10} {:<9} {}", m.name, LEVELS[m.level as usize], m.help);
    }
}

fn run(cfg: Config, asked: Asked) -> Result<(), paint::Error> {
    let weird = engine::needed(&cfg, asked.scene.as_deref()).then(|| engine::Engine::new(cfg.clone(), asked.scene));
    let mut bg = Background::new(cfg, asked.extra, weird)?;
    let done = bg.run();
    let (cw, ch) = bg.cell();
    let (shown, short, held) = bg.pictures();
    stareback::say!("{} frames drawn, {} eye frames, {} cell updates (cell {cw}x{ch}); moving: longest frame {:.0} ms, longest gap {:.0} ms, {} pictures, {} incomplete, {} held back",
        bg.frames,
        bg.eye_frames,
        bg.updates(),
        bg.slowest * 1000.0,
        bg.gap * 1000.0,
        shown,
        short,
        held
    );
    done
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let fail = |code: u8, why: &str| {
        stareback::say!("{why}");
        ExitCode::from(code)
    };
    if args.first().is_some_and(|a| a == watch::HELPER) {
        return match watch::helper(args.get(1).map_or("basic", |m| m)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(1, &e.to_string()),
        };
    }
    let given = match split(&args) {
        Ok(given) => given,
        Err(e) => return fail(2, &format!("error: {e}")),
    };
    let path = given.iter().rfind(|g| g.0 == "config").map_or_else(config::default_path, |g| PathBuf::from(&g.1));
    let (mut cfg, warnings) = config::load(&path);
    let asked = match apply(&given, &mut cfg) {
        Ok(asked) => asked,
        Err(e) => return fail(2, &format!("error: {e}")),
    };
    if asked.help || asked.list_scenes {
        // `stareback --help | head` ends it quietly, as it does other programs
        // SAFETY: a plain call, before there is a second thread
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    }
    if asked.help {
        help();
        return ExitCode::SUCCESS;
    }
    if asked.list_scenes {
        list_scenes();
        return ExitCode::SUCCESS;
    }
    if let Some(name) = &asked.scene {
        if !engine::load_scenes().iter().any(|s| s.meta().name == name) {
            return fail(2, &format!("no scene named '{name}'; --list-scenes shows them"));
        }
    }
    let pidfile = control::default_pidfile();
    if asked.stop {
        return if control::stop_running(&pidfile) { ExitCode::SUCCESS } else { fail(1, "no running instance") };
    }
    config::warn(&warnings);
    if let Some(problem) = display::session_problem(|k| std::env::var(k).ok()) {
        return fail(2, problem);
    }
    // one instance: the lock is taken before anything slow, and the pidfile written right after
    // it, so a second start sees even an instance that is still starting
    let lockfile = pidfile.with_extension("lock");
    let mut lock = match control::take_lock(&lockfile, 0.0) {
        Ok(lock) => lock,
        Err(e) => return fail(1, &format!("cannot lock {}: {e}", lockfile.display())),
    };
    if lock.is_none() {
        let running = control::running_pid(&pidfile);
        if !asked.replace {
            let pid = running.map_or(String::new(), |p| format!(" (pid {p})"));
            return fail(1, &format!("already running{pid}; use --replace to restart it or --stop to stop it"));
        }
        control::stop_running(&pidfile);
        lock = control::take_lock(&lockfile, 10.0).unwrap_or(None);
        if lock.is_none() {
            return fail(1, "the running instance did not stop, or another one took its place");
        }
    }
    if let Err(e) = control::write_pidfile(&pidfile) {
        return fail(1, &format!("cannot write {}: {e}", pidfile.display()));
    }
    let done = run(cfg, asked);
    control::remove_pidfile(&pidfile);
    drop(lock);
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(1, &e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(args: &[&str]) -> Result<(Config, Asked), String> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let mut cfg = Config::default();
        let asked = apply(&split(&args)?, &mut cfg)?;
        Ok((cfg, asked))
    }

    #[test]
    fn options_override_settings() {
        let (c, a) = given(&["--view", "card", "--view=stats", "--no-eye", "--font-size", "12", "--dur", "2.5", "--eyes=few"]).unwrap();
        assert_eq!((c.views, c.eye, c.font_size, c.eyes), (vec!["card", "stats"], false, Some(12), "few"));
        assert_eq!(a.extra.duration, Some(2.5));
        assert!(given(&["--replace", "--simulate-pointer", "--eye"]).unwrap().1.replace);
    }

    #[test]
    fn wrong_options_are_refused() {
        for args in [&["--fps", "1000"][..], &["--bg", "red"], &["--view", "x"], &["--duration", "0"], &["--nope"], &["x"], &["--fps"], &["--stop=1"], &["--s"]] {
            assert!(given(args).is_err(), "{args:?}");
        }
        assert_eq!(given(&["--fps", "0"]).err().unwrap(), "argument --fps: '0': expected 1 to 60");
    }
}
