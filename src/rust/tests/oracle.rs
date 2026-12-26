//! The same inputs must give the same cells as the wallpaper's first version, in Python, gave: oracle.json
//! and oracle-scenes.json were written by it (that version is not in this repository).
mod stage;

use stareback::eye::{Eye, EyeShape, Pupil};
use stareback::grid::{try_hex, Cell, Colour, Grid};
use stareback::livestats::Snapshot;
use stareback::morph::{Mode, Morph};
use stareback::schedule::{Date, Wall};
use stareback::sysinfo::{dominant_colour, parse_ansi, Info};
use stareback::views::{self, Layout, Panel};
use stareback::weird::{draw, facts};
use serde_json::Value;
use stage::{when, Stage, SNAP};

fn read(text: &str) -> Value {
    serde_json::from_str(text).expect("the oracle is JSON")
}

fn int(v: &Value) -> i32 {
    v.as_i64().unwrap() as i32
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}

fn texts(v: &Value) -> Vec<String> {
    list(v).iter().map(|t| text(t).to_string()).collect()
}

fn colour(v: &Value) -> Colour {
    try_hex(text(v)).unwrap()
}

fn grid(v: &Value) -> Grid {
    let palette: Vec<Colour> = list(&v["palette"]).iter().map(colour).collect();
    let mut g = Grid::new();
    for row in list(&v["rows"]) {
        for (c, (ch, ink)) in (int(&row[1])..).zip(text(&row[2]).chars().zip(text(&row[3]).chars())) {
            if ch != ' ' {
                g.set((int(&row[0]), c), ch, palette[ink as usize - 48]);
            }
        }
    }
    g
}

/// The first cells that differ, for a message one can act on.
fn same(what: &str, mut got: Grid, want: &Value) {
    let want = grid(want);
    got.retain(|_, v| v.ch != ' ');
    if got == want {
        return;
    }
    let mut all: Vec<_> = got.iter().chain(want.iter()).map(|(p, _)| p).collect();
    all.sort_unstable();
    all.dedup();
    all.retain(|p| got.get(*p) != want.get(*p));
    let show = |v: Option<Cell>| v.map_or("nothing".into(), |v| format!("{:?} {}", v.ch, v.colour));
    let some: Vec<String> =
        all.iter().take(8).map(|p| format!("{p:?}: Python {}, Rust {}", show(want.get(*p)), show(got.get(*p)))).collect();
    panic!("{what}: {} cells differ (row, col):\n{}", all.len(), some.join("\n"));
}

fn info(logo: &str) -> Info {
    let ubuntu = stage::info();
    if logo == "ubuntu" {
        return ubuntu;
    }
    let logo = parse_ansi(include_str!("../../../tests/fixtures/ff-logo-arch.ansi"));
    Info { accent: dominant_colour(&logo), logo, ..ubuntu }
}

fn hist() -> Vec<f64> {
    (0..60).map(|k| (100.0 * (k as f64 / 7.0).sin()).abs()).collect()
}

#[test]
fn views_and_layout() {
    let oracle = read(include_str!("oracle.json"));
    let none = Snapshot { cpu: 0.0, mem_used_kib: 0, mem_total_kib: 0, uptime_s: 59.0, load: [0.0; 3] };
    let full = Snapshot { cpu: 100.0, mem_used_kib: 32 << 20, mem_total_kib: 32 << 20, uptime_s: 1e7, load: [99.99, 12.345, 0.005] };
    for case in list(&oracle["views"]) {
        let i = info(text(&case["logo"]));
        let (name, eye) = (text(&case["panel"]), case["eye"].as_bool().unwrap());
        let what = format!("{name} {} {}x{} eye {eye}", case["logo"], case["cols"], case["rows"]);
        assert_eq!(i.accent, colour(&case["accent"]), "{what}");
        let hist = hist();
        let stats = |snap: Option<&Snapshot>, n: usize| {
            let back: Vec<f64> = hist[..n].iter().rev().copied().collect();
            views::stats_panel(&i, snap, &hist[..n], &back, &when())
        };
        let you = [("Keys", "9,412 (a lot of them were the wrong ones, really)"), ("Mäuse", "3")];
        let all: Vec<(&str, Panel)> = vec![
            ("card", views::card_panel(&i)),
            ("hardware", views::hardware_panel(&i)),
            ("you", facts::you_panel(&i, &you.map(|(k, v)| (k.into(), v.into())))),
            ("stats none", stats(None, 0)),
            ("stats usual", stats(Some(&SNAP), 60)),
            ("stats full", stats(Some(&full), 7)),
            ("stats idle", stats(Some(&none), 0)),
        ];
        let panels: Vec<Panel> = all.iter().map(|p| p.1.clone()).collect();
        let size = views::content_size(&i, &panels, eye);
        assert_eq!([size.0, size.1], [0, 1].map(|k| int(&case["size"][k])), "{what}");
        let lay = Layout::fit(int(&case["cols"]), int(&case["rows"]), &i, &panels, eye);
        assert_eq!([lay.col0, lay.row0, lay.panel_col], [0, 1, 2].map(|k| int(&case["layout"][k])), "{what}");
        let panel = &all.iter().find(|p| p.0 == name).unwrap().1;
        if name == "you" {
            continue; // Python's was in German here, which is gone
        }
        same(&what, lay.grid(&i, panel, !eye), &case["grid"]);
        let mut instant = vec![];
        for p in (0..100).flat_map(|r| (0..400).map(move |c| (r, c))) {
            if lay.is_instant(panel, p) {
                instant.push(p);
            }
        }
        let want: Vec<_> = list(&case["instant"]).iter().map(|p| (int(&p[0]), int(&p[1]))).collect();
        assert_eq!(instant, want, "{what}");
    }
}

#[test]
fn the_eye() {
    let oracle = read(include_str!("oracle.json"));
    let cases = list(&oracle["eye"]);
    assert!(cases.len() > 35);
    for case in cases {
        let mut short = case.clone();
        short.as_object_mut().unwrap().remove("grid");
        let shape = EyeShape::new(int(&case["w"]), int(&case["h"]), num(&case["aspect"]));
        let mut eye = Eye::new(shape, colour(&case["accent"]), colour(&case["bg"]));
        eye.events.none = true;
        for k in 0..int(&case["steps"]) {
            eye.step(k as f64 * 0.05, num(&case["pointer"][0]), num(&case["pointer"][1]));
        }
        assert!((eye.yaw.pos - num(&case["yaw"])).abs() < 1e-9 && (eye.pitch.pos - num(&case["pitch"])).abs() < 1e-9);
        eye.pupil *= num(&case["pupil"]);
        (eye.lid_base, eye.blink) = (num(&case["lid"]), num(&case["blink"]));
        eye.pupil_shape = match text(&case["shape"]) {
            "slit" => Pupil::Slit,
            "double" => Pupil::Double,
            _ => Pupil::Round,
        };
        assert_eq!(eye.busy(), case["busy"].as_bool().unwrap(), "{short}");
        same(&short.to_string(), eye.grid(7, 3), &case["grid"]);
    }
}

#[test]
fn the_morph() {
    let oracle = read(include_str!("oracle.json"));
    let i = info("ubuntu");
    let lay = Layout::fit(286, 60, &i, &[views::card_panel(&i), views::hardware_panel(&i)], true);
    let hist = hist();
    let mut m = Morph::default();
    for step in list(&oracle["morph"]) {
        let (name, at) = (text(&step["panel"]), num(&step["at"]));
        let panel = match name.split_once(' ') {
            None if name == "card" => views::card_panel(&i),
            None => views::hardware_panel(&i),
            Some((_, second)) => {
                let s: usize = second.parse().unwrap();
                let wall = Wall::new(Date { year: 2026, month: 12, day: 16 }, 15, 4, s as i32);
                views::stats_panel(&i, Some(&SNAP), &hist[s..s + 30], &hist[s..s + 40], &wall)
            }
        };
        let mode = if step["mode"] == "view" { Mode::View } else { Mode::Live };
        let n = m.set_target(&lay.grid(&i, &panel, false), at, mode, |p| lay.is_instant(&panel, p));
        assert_eq!(n as i32, int(&step["changed"]), "{name} at {at}");
        for f in list(&step["frames"]) {
            let t = num(&f["t"]);
            same(&format!("{name} at {t}"), m.grid(t), &f["grid"]);
            assert_eq!(m.animating(t), f["animating"].as_bool().unwrap(), "{name} at {t}");
        }
    }
}

#[test]
fn draw_helpers() {
    let oracle = read(include_str!("oracle.json"));
    let d = &oracle["draw"];
    for m in list(&d["mix"]) {
        assert_eq!(draw::mix(colour(&m[0]), colour(&m[1]), num(&m[2])), colour(&m[3]), "{m}");
    }
    for l in list(&d["luminance"]) {
        assert!((draw::luminance(colour(&l[0])) - num(&l[1])).abs() < 1e-12);
    }
    for w in list(&d["wrap"]) {
        assert_eq!(draw::wrap(text(&d["text"]), int(&w[0])), texts(&w[1]));
    }
    assert_eq!(draw::boxed(&["a", "längere Zeile"], ""), texts(&d["box"][0][1]));
    assert_eq!(draw::boxed(&["a"], "Titel"), texts(&d["box"][1][1]));
    for f in list(&d["fit_big"]) {
        assert_eq!(draw::fit_big("Was war? 0123456789:.'-! ÄÖÜ", int(&f[0])), texts(&f[1]));
    }
    for f in list(&d["fade"]) {
        assert!((draw::fade(num(&f[0]), num(&f[1])) - num(&f[2])).abs() < 1e-12, "{f}");
    }
    let grids = d["grids"].as_object().unwrap();
    for (name, want) in grids {
        let mut g = Grid::new();
        for r in 0..12 {
            draw::put(&mut g, r, 0, &".".repeat(40), draw::DIM);
        }
        let hi = draw::big("Hi 2?");
        match name.as_str() {
            "put" => draw::put(&mut g, 2, 3, "a b  ü", draw::RED),
            "put solid" => draw::put_solid(&mut g, 2, 3, "a b  ü", draw::RED),
            "art" => draw::art(&mut g, 1, 4, &hi, draw::CYAN),
            "art solid" => draw::art_solid(&mut g, 1, 4, &hi, draw::CYAN),
            "clear" => draw::clear(&mut g, 2, 2, 4, 9),
            "tint" => g = draw::tint(g, draw::ORANGE, 0.3),
            "line" => {
                draw::line(&mut g, (1.0, 1.0), (9.4, 30.2), 'x', draw::RED);
                draw::line(&mut g, (11.0, 3.0), (2.0, 1.0), 'y', draw::BLUE);
            }
            "ellipse" => draw::ellipse(&mut g, (5.5, 18.0), (4.2, 12.7), 'o', draw::GREEN),
            "ellipse step" => draw::ellipse_step(&mut g, (5.0, 18.0), (4.0, 12.0), 'o', draw::GREEN, 3.0),
            other => {
                let t = other.strip_prefix("dissolve ").unwrap().parse().unwrap();
                draw::dissolve(&mut g, 3, 2, "it dissolves, all of it", draw::WHITE, t, 5.0, 77);
            }
        }
        same(name, g, want);
    }
}

/// Frames a second in Python where it was not 12: the eye's way depends on its steps.
#[rustfmt::skip]
const RATES: &[(f64, &str)] = &[
    (2.0, "countdown"),
    (3.0, "dont-blink"),
    (4.0, "blue clock-pupil testbild tiger"),
    (5.0, "clippy crawl wednesday"),
    (6.0, "achievement birthday modem sss standoff wild-app"),
    (8.0, "brain-fire dvd forgotten kernel-panic machine-vision same-procedure this-is-fine"),
    (10.0, "alert back-chaos bonfire colour-shift eye-leak melt moorhuhn over-9000 sauron static sunglasses t-rex the-line time-card torn-rows wave you-died"),
    (20.0, "angel"),
];

/// Scenes that are meant to be others than in Python.
const CHANGED: &str =
    "back-chaos brain-fire brot crawl melt moorhuhn same-procedure sunglasses testbild time-card";

/// Two frames of each scene in which no random number shows. A scene that is not ported yet is
/// passed over; SCENES=hal,morpheus in the environment compares only those.
#[test]
fn scenes() {
    let oracle = read(include_str!("oracle-scenes.json"));
    let wanted = std::env::var("SCENES").unwrap_or_default();
    let (mut played, mut missing, mut wrong) = (0, vec![], 0);
    for (name, frames) in oracle.as_object().unwrap() {
        if !wanted.is_empty() && !wanted.split(',').any(|n| n == name) || CHANGED.split(' ').any(|n| n == name) {
            continue;
        }
        let mut s = Stage::new(1366, 768, (12, 24), |_| ());
        s.eye.events.none = true;
        s.fps = Some(RATES.iter().find(|r| r.1.split(' ').any(|n| n == name)).map_or(12.0, |r| r.0));
        let Some(i) = s.find(name) else {
            missing.push(name.as_str());
            continue;
        };
        let mut want = list(frames).iter();
        let compared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // scenes are drawn more often here than in Python: compare them at Python's moments
            let m = *s.engine.scenes[i].meta();
            let at = |k: usize| num(&list(frames)[k]["t"]) / m.length;
            s.play(i, [at(0), at(1)], |_, shot| {
                let want = want.next().unwrap();
                assert!((shot.t - num(&want["t"])).abs() < 1e-6, "{name}: another length or fps than in Python");
                same(&format!("{name}, text at {:.2} s", shot.t), shot.text, &want["text"]);
                same(&format!("{name}, eye at {:.2} s", shot.t), shot.eye, &want["eye"]);
            });
            assert!(s.engine.failed.is_empty());
        }));
        wrong += compared.is_err() as i32;
        played += 1;
    }
    println!("{played} scenes compared; not ported: {}", missing.join(" "));
    assert!(missing.is_empty());
    assert_eq!(wrong, 0, "scenes that draw something else than in Python, see above");
}
