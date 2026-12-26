//! Every scene, played from start to end without a window, at three screen sizes: it must not
//! panic, flash or draw outside the screen. One test a module, so
//! `cargo test --release --test scenes scenes_films` tests one; SCENES=hal,morpheus in the
//! environment takes only those scenes.
mod stage;

use std::collections::HashMap;

use stareback::config::Config;
use stareback::grid::{hex, Colour, Grid};
use stareback::views::stats_panel;
use stareback::weird::draw::luminance;
use stareback::weird::scene::{Meta, EYE, FRAME, LOOK, TARGET};
use stareback::weird::{MODULES, PACKS, TONES};
use stage::{when, Stage, SNAP};

// --- the flash check--------------------------------------------

// cells of 12x24 pixels: the 341x256 pixels of WCAG 2.3.1's general threshold
const WINDOW: (i32, i32) = (11, 28);
const LETTER: f64 = 0.35; // the part of a cell a letter or sign fills, at most
const STEP: (i32, i32) = (WINDOW.0 / 2 + 1, WINDOW.1 / 2);

fn ink(ch: char) -> f64 {
    match ch {
        '█' => 1.0,
        '▓' => 0.75,
        '▒' | '▀' | '▄' | '▌' | '▐' => 0.5,
        '░' => 0.25,
        ' ' => 0.0,
        '■' => 0.5,
        '●' | '▃' => 0.4,
        '▅' => 0.65,
        '▆' => 0.75,
        '▇' => 0.9,
        _ => LETTER,
    }
}

/// Per window of about 341x256 pixels (they overlap by half): the times its brightness turned,
/// up or down, over at least a quarter of the window by a tenth of the full range. Two turns make
/// one flash. A cell counts with the part of it that its character fills with ink.
#[derive(Default)]
struct Swings {
    marks: HashMap<(i32, i32), Vec<f64>>,
    way: HashMap<(i32, i32), bool>,
    last: Option<Grid>,
}

impl Swings {
    fn add(&mut self, t: f64, text: &Grid, eye: &Grid) {
        let mut now = text.clone();
        for (p, v) in eye.iter() {
            now.put(p, v);
        }
        if let Some(last) = self.last.replace(now.clone()) {
            let (a, b) = (now.room(), last.room());
            let (rows, cols) = (a.0.min(b.0)..(a.0 + a.2).max(b.0 + b.2), a.1.min(b.1)..(a.1 + a.3).max(b.1 + b.3));
            let mut tiles: HashMap<(i32, i32, bool), f64> = HashMap::new();
            let light = |g: &Grid, p| g.get(p).map_or((0.0, 0.0), |v| (luminance(v.colour), ink(v.ch)));
            for p in rows.flat_map(|r| cols.clone().map(move |c| (r, c))) {
                let ((new, a), (old, b)) = (light(&now, p), light(&last, p));
                if (new - old).abs() >= 0.1 {
                    let key = (p.0.div_euclid(STEP.0), p.1.div_euclid(STEP.1), new > old);
                    *tiles.entry(key).or_default() += a.max(b);
                }
            }
            let around = [(0, 0), (0, 1), (1, 0), (1, 1)];
            let windows: std::collections::BTreeSet<_> =
                tiles.keys().flat_map(|k| around.map(|(a, b)| (k.0 - a, k.1 - b, k.2))).collect();
            for (r, c, up) in windows {
                let n: f64 = around.iter().filter_map(|(a, b)| tiles.get(&(r + a, c + b, up))).sum();
                if n >= (WINDOW.0 * WINDOW.1) as f64 / 4.0 && self.way.insert((r, c), up) != Some(up) {
                    self.marks.entry((r, c)).or_default().push(t);
                }
            }
        }
    }

    /// More than three flashes within any one second, in any window.
    fn flashes(&self) -> bool {
        let in_second = |times: &[f64], t: f64| times.iter().filter(|m| (t..t + 1.0).contains(*m)).count();
        self.marks.values().any(|times| times.iter().any(|t| in_second(times, *t) > 6))
    }
}

#[test]
fn the_flash_check_notices_a_flashing_block_and_lets_a_slow_one_pass() {
    let film = |rows: i32, cols: i32, hold: i32| {
        let mut s = Swings::default();
        for k in 0..36 {
            let mut g = Grid::new();
            for p in (0..rows * cols).filter(|_| k / hold % 2 == 1) {
                g.set((20 + p / cols, 30 + p % cols), '█', hex("#ffffff"));
            }
            s.add(k as f64 / 12.0, &g, &Grid::new());
        }
        s.flashes()
    };
    assert!(film(28, 140, 1)); // 1680x672 pixels at 6 a second
    assert!(film(11, 28, 1));
    assert!(!film(28, 140, 3)); // 2 a second
    assert!(!film(3, 12, 1)); // small
}

// --- every scene ------------------------------------------------------------------------------------

fn wanted(name: &str) -> bool {
    match std::env::var("SCENES") {
        Ok(list) if !list.is_empty() => list.split(',').any(|n| n == name),
        _ => true,
    }
}

fn play(meta: &Meta, (w, h): (i32, i32), count: i32, set: impl FnOnce(&mut Config), mut see: impl FnMut(&Stage, stage::Shot)) {
    let mut s = Stage::new(w, h, (12, 24), set);
    let i = s.find(meta.name).expect("it is registered");
    s.play(i, (0..count).map(|k| k as f64 / count as f64), &mut see);
    assert!(s.engine.failed.is_empty(), "{} panicked at {w}x{h}, see above", meta.name);
}

/// A scene that overrides a hook without naming it in `Meta::hooks` would draw nothing.
fn hooks_are_named(meta: &Meta) {
    let mut s = Stage::new(3440, 1440, (12, 24), |_| ());
    let i = s.find(meta.name).unwrap();
    let (base, eye) = (s.base(), s.eye.grid(s.layout.col0, s.layout.row0));
    s.engine.begin(i, 0.0);
    let (scene, ctx) = (&mut s.engine.scenes[i], &mut s.engine.ctx);
    let mut used = 0;
    for k in 0..40 {
        let t = meta.length * k as f64 / 40.0;
        ctx.now = t;
        used |= TARGET * (scene.target(ctx, base.clone()) != base) as u8;
        used |= FRAME * (scene.frame(ctx, t, base.clone()) != base) as u8;
        used |= EYE * (scene.eye(ctx, t, eye.clone()) != eye) as u8;
        used |= LOOK * scene.look(ctx, t).is_some() as u8;
    }
    let missing = used & !meta.hooks;
    let names = [(TARGET, "TARGET"), (FRAME, "FRAME"), (EYE, "EYE"), (LOOK, "LOOK")];
    let missing: Vec<_> = names.iter().filter(|n| missing & n.0 != 0).map(|n| n.1).collect();
    assert!(missing.is_empty(), "{}: `hooks` in its Meta lacks {missing:?}", meta.name);
}

fn check(module: &str) {
    let scenes = MODULES.iter().find(|m| m.0 == module).expect("a module of this name").1();
    let metas: Vec<Meta> = scenes.iter().map(|s| *s.meta()).filter(|m| wanted(m.name)).collect();
    for m in &metas {
        let known = m.pack.is_empty() || PACKS.contains(&m.pack);
        assert!(known && m.tones.iter().all(|t| TONES.contains(t)), "{}: pack or tone", m.name);
        assert!(!m.help.is_empty() && (1..=4).contains(&m.level) && m.length > 0.0, "{}", m.name);
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|pool| {
        let work = || {
            while let Some(m) = metas.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                hooks_are_named(m);
                let count = if m.still { 60 } else { 60.max((m.length * m.fps()).ceil() as i32) };
                let (mut light, mut slow, mut k) = (Swings::default(), Swings::default(), 0);
                play(m, (3440, 1440), count, |_| (), |_, s| {
                    light.add(s.t, &s.text, &s.eye);
                    if k % 5 == 0 {
                        slow.add(s.t, &s.text, &s.eye); // a soft swing is small from one frame to the next
                    }
                    k += 1;
                });
                assert!(!slow.flashes() || !m.smooth, "{} flashes softly: {:?}", m.name, slow.marks);
                assert!(!light.flashes(), "{} flashes: {:?}", m.name, light.marks);
                for size in [(1366, 768), (640, 480)] {
                    let set = |c: &mut Config| c.eyes = "thousand";
                    play(m, size, 400, set, |stage, s| {
                        // without FRAME it is only the card itself, which may be wider than the screen
                        let inside = |(r, c): (i32, i32)| (0..stage.rows).contains(&r) && (0..stage.cols).contains(&c);
                        assert!(m.hooks & FRAME == 0 || s.text.iter().all(|(p, _)| inside(p)), "{} at {size:?}", m.name);
                    });
                }
            }
        };
        for _ in 0..4 {
            pool.spawn(work);
        }
    });
    println!("{module}: {} scenes", metas.len());
}

macro_rules! modules {
    ($($name:ident)*) => {
        $(#[test] fn $name() { check(stringify!($name)) })*
        #[test]
        fn every_module_has_its_test() {
            let tested = [$(stringify!($name)),*];
            // the real eye needs its pictures: tests/real.rs
            let all: Vec<_> = MODULES.iter().map(|m| m.0).filter(|m| *m != "scenes_real").collect();
            assert_eq!(all, tested);
        }
    };
}

modules! {
    scenes_core scenes_eyes scenes_films scenes_games scenes_glitch
    scenes_internet scenes_long scenes_memes scenes_narrator scenes_you
}

#[test]
fn no_two_scenes_share_a_name() {
    let mut names: Vec<_> = MODULES.iter().flat_map(|m| m.1()).map(|s| s.meta().name).collect();
    names.sort_unstable();
    assert!(names.windows(2).all(|n| n[0] != n[1]), "{names:?}");
}

/// In the stats view no lie, wrong letter or shuffled panel touches the clock's rows.
#[test]
fn the_clock_never_lies() {
    let mut s = Stage::new(3440, 1440, (12, 24), |_| ());
    let lay = s.layout;
    let panel = stats_panel(&s.info, Some(&SNAP), &[10.0; 60], &[20.0; 60], &when());
    s.engine.show_panel(&panel, lay.row0, lay.col0 + lay.panel_col, "stats");
    let base = lay.grid(&s.info, &panel, false);
    let mut played = 0;
    for name in ["lying-line", "lying-panel", "wrong-character", "mayonnaise", "out-of-order"] {
        let i = s.find(name).unwrap();
        if !s.engine.scenes[i].ready(&s.engine.ctx) {
            continue;
        }
        played += 1;
        for _ in 0..20 {
            s.engine.begin(i, 0.0);
            let grid = s.engine.target(base.clone());
            for (p, v) in base.iter().filter(|(p, v)| p.0 < lay.row0 + 7 && v.ch == '█') {
                assert_eq!(grid.get(p), Some(v), "{name}");
            }
        }
    }
    assert!(played > 0);
}

#[test]
fn small_eyes_step_aside_for_what_moves_between_the_cells() {
    let mut s = Stage::new(3440, 1440, (12, 24), |c| c.eyes = "thousand");
    let i = s.find("dvd").unwrap();
    let (mut seen, mut gone) = (0, 0);
    s.play(i, (1..100).map(|k| k as f64 / 100.0), |stage, _| {
        assert!(!stage.loose.is_empty());
        for e in stage.engine.ctx.swarm.as_ref().unwrap().eyes.iter().filter(|e| e.size.is_some()) {
            let (r, c, h, w) = e.area();
            let (r, c, h, w) = (r as f64, c as f64, h as f64, w as f64);
            let hit = stage.loose.iter().any(|l| r - 1.0 < l.row && l.row < r + h && c - 1.0 < l.col && l.col < c + w);
            assert!(!(hit && e.out), "the logo flies over the eye at {r}, {c}");
            (seen, gone) = (seen + e.out as i32, gone + hit as i32);
        }
    });
    assert!(seen > 2000 && gone > 10, "{seen} {gone}");
}

/// The swarm keeps clear of what a scene writes.
#[test]
fn small_eyes_step_aside_for_text() {
    let mut s = Stage::new(3440, 1440, (12, 24), |c| c.eyes = "thousand");
    let i = s.find("whisper-creepy").unwrap();
    let grey: Colour = stareback::weird::draw::GREY;
    let mut seen = 0;
    s.play(i, [0.5], |stage, shot| {
        let swarm = stage.engine.ctx.swarm.as_ref().unwrap();
        let words: Vec<_> = shot.text.iter().filter(|(_, v)| v.colour == grey).map(|(p, _)| p).collect();
        assert!(!words.is_empty());
        for e in swarm.eyes.iter().filter(|e| e.out) {
            let (r, c, h, w) = e.area();
            assert!(words.iter().all(|p| p.0 < r || p.0 >= r + h || p.1 < c - 1 || p.1 > c + w));
            seen += 1;
        }
    });
    assert!(seen > 20, "{seen}");
}
