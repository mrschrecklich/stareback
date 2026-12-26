//! The real eye's scenes from start to end with a few real pictures (eyes-small.pack), without a
//! window: nothing panics, the panel stays free, and nothing flashes. `$STAREBACK_EYES` with the whole
//! file checks the look the pictures give as well.
mod stage;

use stareback::cover::Rect;
use stareback::real::lens::Part;
use stareback::real::pack::{Pack, H, W};
use stareback::real::turn::{Real, Turn};
use stage::Stage;

const WAYS: [&str; 4] = ["real-glitch", "real-changing", "real-birth", "real-hatching"];

fn small() -> Pack {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/eyes-small.pack");
    Pack::open(&path).unwrap()
}

/// Plays a scene 30 times a second, or every `skip`th of these frames.
fn play(way: &str, level: &'static str, size: (i32, i32), cell: (i32, i32), skip: usize, mut see: impl FnMut(&Stage, f64, &Real)) -> Stage {
    let mut s = Stage::new(size.0, size.1, cell, |c| c.weirdness = level);
    s.engine.give(Turn::new(small()));
    let i = s.find(way).unwrap();
    s.engine.begin(i, 10.0);
    let (mut k, mut long, mut page) = (0, 1.0, Default::default());
    while k as f64 / 30.0 < long {
        let t = k as f64 / 30.0;
        let at = (900.0 * (t * 0.7).sin(), 500.0 * (t * 0.4).cos());
        let mut real = s.engine.real(10.0 + t, at, (0.1, 0.0)).unwrap_or_else(|| panic!("{way} ended after {t} s"));
        if real.new == Some(Part::All) {
            page = (real.cells.clone(), real.cover.clone());
        } else {
            (real.cells, real.cover) = page.clone(); // what is still on the screen
        }
        long = s.engine.real_long().unwrap();
        see(&s, t, &real);
        k += skip;
    }
    s.engine.end(10.0 + long);
    s
}

fn each_way(level: &'static str) {
    for way in WAYS {
        let mut last = None;
        let mut lit = 0;
        let mut company = 0;
        let s = play(way, level, (3440, 1440), (10, 20), 7, |s, t, real| {
            let panel = s.layout.col0 + s.layout.panel_col;
            assert!(real.cells.iter().all(|((_, c), _)| c < panel), "{way} {t}: a character over the panel");
            let (_, _, h, w) = real.area;
            assert_eq!(real.cover.len(), (h * w) as usize);
            // nor any light: the panel's cells stay covered, and beside them it has faded
            for i in 0..real.cover.len() {
                assert!(real.cover[i] || i as i32 % w + real.area.1 < panel, "{way} {t}: light under the panel");
            }
            // a character hides the light, but for the thin ones of the way back
            for ((r, c), _) in real.cells.iter() {
                let i = ((r - real.area.0) * w + c - real.area.1) as usize;
                assert!(real.cover[i] || way == "real-glitch" || way == "real-changing", "{way} {t}");
            }
            for o in &real.others {
                assert!(level == "unhinged" && real.others.len() <= 2);
                let (r, c, h, w) = o.area;
                assert!(r >= 0 && c >= 0 && r + h <= s.rows && c + w <= s.cols, "an eye beyond the screen");
                let (r0, c0, h0, w0) = s.engine.ctx.content();
                assert!(r >= r0 + h0 || r0 >= r + h || c >= c0 + w0 || c0 >= c + w, "an eye over the panel");
                let (r0, c0, h0, w0) = real.area;
                assert!(r >= r0 + h0 || r0 >= r + h || c >= c0 + w0 || c0 >= c + w, "two lights in one cell flicker");
            }
            company += real.others.iter().filter(|o| o.lit).count();
            assert!(real.gaze.0.abs() < 0.9 && real.gaze.1.abs() < 0.9);
            lit += real.light.is_some() as i32;
            last = Some((real.light.is_some(), real.cells.clone(), real.tears.len()));
        });
        let (light, cells, tears) = last.unwrap();
        assert!(lit > 3, "{way}: the real eye was never seen");
        assert!(!light && tears == 0 && !cells.is_empty(), "{way} at {level} ends with the character eye alone");
        assert_eq!(company > 0, level == "unhinged" && ["real-glitch", "real-changing"].contains(&way), "{way}");
        assert!(s.engine.active().is_none() && s.engine.real_long().is_none());
    }
}

#[test]
fn every_way_ends_as_the_character_eye_subtle() {
    each_way("subtle");
}

#[test]
fn every_way_ends_as_the_character_eye_haunted() {
    each_way("haunted");
}

#[test]
fn every_way_ends_as_the_character_eye_unhinged() {
    each_way("unhinged");
}

#[test]
fn it_plays_on_other_screens_and_cells() {
    for (size, cell) in [((1280, 720), (8, 15)), ((2560, 1440), (13, 24)), ((3840, 2160), (17, 33))] {
        play("real-hatching", "odd", size, cell, 20, |_, _, _| ());
        play("real-glitch", "subtle", size, cell, 40, |_, _, _| ());
    }
}

#[test]
fn the_light_never_flashes() {
    // brightness turning over a quarter of a 341x256 window by a tenth of the full range, on tiles
    // of 32x32 pixels; two turns make one flash, and there may be three in a second
    const SIDE: usize = 16; // of a tile's own pixels, two of the screen's each
    let (gw, gh) = (W / SIDE, H / SIDE);
    for way in ["real-glitch", "real-birth", "real-hatching"] {
        let mut old: Vec<f64> = vec![];
        let mut turns: Vec<Vec<(f64, bool)>> = vec![vec![]; gw * gh];
        play(way, "odd", (3440, 1440), (10, 20), 1, |s, t, real| {
            if t > 24.0 {
                return;
            }
            let (tile, _, _) = s.engine.tile().unwrap();
            let (_, _, _, w) = real.area;
            let shown = |x: usize, y: usize| {
                let (c, r) = ((x * 2 + 60) / 10, (y * 2 + 34) / 20);
                real.light.is_some() && !real.cover[(r * w as usize + c).min(real.cover.len() - 1)]
            };
            let new: Vec<f64> = (0..gw * gh)
                .map(|i| {
                    let (x, y) = (i % gw * SIDE + SIDE / 2, i / gw * SIDE + SIDE / 2);
                    let p = tile[y * W + x];
                    if shown(x, y) { stareback::weird::draw::luminance(stareback::grid::Colour(p)) } else { 0.005 }
                })
                .collect();
            for (i, (a, b)) in old.iter().zip(&new).enumerate() {
                let up = b > a;
                if (b - a).abs() >= 0.1 && turns[i].last().is_none_or(|l| l.1 != up) {
                    turns[i].push((t, up));
                }
            }
            old = new;
        });
        // a quarter of the window is 21 of these places
        let busy = |t: f64| turns.iter().filter(|v| v.iter().filter(|m| (t..t + 1.0).contains(&m.0)).count() > 6).count();
        let worst = (0..24).map(|t| busy(t as f64)).max().unwrap();
        assert!(worst < 21, "{way}: {worst} places flash more than three times a second");
    }
}

fn meet(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Two lights in one cell would wipe each other out in turns, fifteen times a second.
#[test]
fn the_others_stay_clear_of_the_big_one() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "unhinged");
    s.engine.give(Turn::new(small()));
    let i = s.find("real-changing").unwrap();
    let mut seen = 0;
    for k in 0..40 {
        let now = 10.0 + k as f64 * 200.0;
        s.engine.begin(i, now);
        let real = s.engine.real(now, (0.0, 0.0), (0.0, 0.0)).unwrap();
        assert!(real.others.iter().all(|o| !meet(o.area, real.area) && !meet(o.area, s.engine.ctx.content())));
        assert!(real.others.len() < 2 || !meet(real.others[0].area, real.others[1].area));
        seen += real.others.len();
        s.engine.end(now + 1.0);
    }
    assert!(seen > 40, "{seen} in 40 visits");
}

/// A longer line in the panel is no new layout; a panel elsewhere is one.
#[test]
fn the_others_stay_when_a_line_grows() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "unhinged");
    s.engine.give(Turn::new(small()));
    let i = s.find("real-changing").unwrap();
    s.engine.begin(i, 10.0);
    let count = |s: &mut Stage, t: f64| s.engine.real(t, (0.0, 0.0), (0.0, 0.0)).unwrap().others.len();
    let n = count(&mut s, 10.0);
    assert!(n > 0);
    s.engine.ctx.panel.3 += 3;
    assert_eq!(count(&mut s, 10.1), n);
    s.engine.ctx.panel.1 += 3;
    assert_eq!(count(&mut s, 10.2), 0);
}

/// The light has faded where the panel begins: no cut.
#[test]
fn the_light_fades_before_the_panel() {
    let mut brightest = 0;
    play("real-changing", "odd", (3440, 1440), (10, 20), 45, |s, _, real| {
        let Some(zoom) = real.light else { return };
        let (tile, unit, _) = s.engine.tile().unwrap();
        let bg = s.engine.cfg.bg.channels();
        let (_, c, _, w) = s.engine.ctx.eye_box.unwrap();
        let panel = ((s.layout.col0 + s.layout.panel_col - c) as f64 - w as f64 / 2.0) * 10.0;
        for (i, p) in tile.iter().enumerate() {
            let x = ((i % W) as f64 + 0.5 - W as f64 / 2.0) * 2.0 * unit * zoom;
            let p = stareback::grid::Colour(*p).channels();
            let more = (0..3).map(|c| p[c] - bg[c]).max().unwrap();
            if x > panel - 3.0 {
                assert!(more <= 1, "{more} at {x} of {panel}");
            } else if x > panel - 60.0 {
                brightest = brightest.max(more);
            }
        }
    });
    assert!(brightest > 5, "there was light beside it: {brightest}");
}

/// Another eye's light has faded where its cells end.
#[test]
fn the_others_have_no_edge() {
    let mut seen = 0;
    play("real-changing", "unhinged", (3440, 1440), (10, 20), 45, |s, _, real| {
        for (n, o) in real.others.iter().enumerate().filter(|(_, o)| o.lit) {
            let ((tile, (w, h), _), bg) = (s.engine.other_tile(n).unwrap(), s.engine.cfg.bg.channels());
            let step = (W / w) as f64;
            let half = (o.area.3 as f64 * 10.0 / 4.0 / o.unit, o.area.2 as f64 * 20.0 / 4.0 / o.unit);
            for y in 0..h {
                for x in 0..w {
                    let from = |v: usize, n: usize| (v as f64 + 0.5 - n as f64 / 2.0).abs() * step;
                    let (dx, dy) = (from(x, w), from(y, h));
                    if dx > half.0 - 2.0 || dy > half.1 - 2.0 {
                        let p = stareback::grid::Colour(tile[y * w + x]).channels();
                        assert!((0..3).all(|c| p[c] - bg[c] <= 1), "{p:?} at {x} {y}");
                    }
                }
            }
            seen += 1;
        }
    });
    assert!(seen > 5);
}

/// A click makes it flinch, and it stays long enough for that; beside it nothing happens.
#[test]
fn a_click_hurts_the_real_eye() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "haunted");
    s.engine.give(Turn::new(small()));
    let i = s.find("real-changing").unwrap();
    s.engine.begin(i, 10.0);
    let (r, c, h, w) = s.engine.ctx.eye_box.unwrap();
    let at = ((c as f64 + w as f64 / 2.0) * 10.0, (r as f64 + h as f64 / 2.0) * 20.0);
    let shown = |s: &mut Stage, t: f64| s.engine.real(10.0 + t, (0.0, 0.0), (0.0, 0.0)).unwrap().new;
    shown(&mut s, 0.0);
    s.engine.click(10.1, at);
    let long = s.engine.real_long().unwrap();
    shown(&mut s, 14.0);
    assert_eq!(s.engine.real_long().unwrap(), long, "while it changes nothing hurts");
    let live = long - 5.6 - 2.6; // after its life come the grief and the way back
    let mut t = 14.0;
    while t + 1.0 < live - 0.5 {
        t += 1.0;
        shown(&mut s, t);
    }
    assert!(!s.engine.click(10.0 + t, (0.0, 0.0)));
    assert!(s.engine.click(10.0 + t, at));
    shown(&mut s, t + 0.01);
    let longer = s.engine.real_long().unwrap();
    assert!(longer > long, "{longer} {long}: it does not go in the middle of it");
    // every picture of a clip is a new one, 30 times a second: it does not only live
    let whole = (1..=30).filter(|k| shown(&mut s, t + 0.01 + *k as f64 / 30.0) == Some(Part::All)).count();
    assert!(whole >= 29, "{whole}");
    s.engine.end(10.0 + t);
}

/// As the wallpaper runs it: it never waits for a picture, threads fetch them ahead, sixty frames
/// a second, and between the whole pictures only the ball.
#[test]
fn it_runs_without_waiting() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "unhinged");
    let mut pack = small();
    pack.patient = false;
    s.engine.give(Turn::new(pack));
    let i = s.find("real-changing").unwrap();
    s.engine.begin(i, 10.0);
    let (mut whole, mut ball, mut first, mut others, mut seen) = (0, 0, None, 0, 0);
    let bg = s.engine.cfg.bg.channels();
    // the small file has the pictures around this gaze only
    let off = |x: f64, y: f64| {
        let to = stareback::real::gaze::aim(x, y);
        (to.0 + 15.0).hypot(to.1 + 6.7)
    };
    let places = (-200..200).flat_map(|x| (-100..100).map(move |y| (x as f64 * 10.0, y as f64 * 10.0)));
    let rest = places.min_by(|a, b| off(a.0, a.1).total_cmp(&off(b.0, b.1))).unwrap();
    for k in 0..23 * 60 {
        let t = k as f64 / 60.0;
        let at = (rest.0 + 40.0 * (t * 5.0).sin(), rest.1); // it never rests, so the eye does not look away
        let real = s.engine.real(10.0 + t, at, (0.1, 0.0)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(4)); // four times as fast as in truth
        if t > 6.0 {
            assert!(real.light.is_some(), "{t}: no light");
        }
        if (12.5..18.0).contains(&t) {
            whole += (real.new == Some(Part::All)) as i32;
            ball += (real.new == Some(Part::Ball)) as i32;
            let light = |p: &u32| stareback::grid::Colour(*p).channels()[1] - bg[1];
            seen += (s.engine.tile().unwrap().0.iter().map(light).max() > Some(40)) as i32;
        }
        for (n, o) in real.others.iter().enumerate().filter(|(_, o)| o.new.is_some()) {
            others += 1;
            // the first that is seen of another eye are its shut lids
            first.get_or_insert((s.engine.lids()[n], o.new));
        }
    }
    // twelve a second, and all while it blinks
    assert!((60..200).contains(&whole), "{whole} whole pictures in 5.5 s");
    assert!(seen > 200, "an eye in {seen} of 330 frames");
    assert!(ball > 100, "{ball} times the ball alone");
    let (lid, new) = first.expect("other eyes");
    assert!(lid > 0.7 && new == Some(Part::All) && others > 20, "{lid} {new:?} {others}");
    let (shown, _, held) = s.engine.pictures();
    assert!(held * 5 < shown, "{held} held back, {shown} shown");
    s.engine.end(40.0);
}

/// While lids move all of the picture is new each time: the skin around the ball moves with them.
#[test]
fn the_skin_goes_with_the_lids() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "unhinged");
    s.engine.give(Turn::new(small()));
    let i = s.find("real-changing").unwrap();
    s.engine.begin(i, 10.0);
    let (mut old, mut moved, mut blinks) = (vec![], 0, 0);
    let mut before = 0.0;
    for k in 0..30 * 60 {
        let t = k as f64 / 60.0;
        let real = s.engine.real(10.0 + t, (300.0, 100.0), (0.1, 0.0)).unwrap();
        let lids = s.engine.lids();
        for (n, o) in real.others.iter().enumerate().filter(|(_, o)| o.new.is_some()) {
            if old.get(n).is_some_and(|v: &f64| (v - lids[n]).abs() > 0.02) {
                assert_eq!(o.new, Some(Part::All), "{t}: only the ball while lid {n} moves");
                moved += 1;
            }
            old.resize(lids.len(), 1.0);
            old[n] = lids[n];
        }
        let shut = s.engine.shut();
        if (12.0..18.0).contains(&t) && before > 0.0 && shut > 0.0 {
            assert_eq!(real.new, Some(Part::All), "{t}: only the ball in a blink");
            blinks += 1;
        }
        before = shut;
    }
    assert!(moved > 10 && blinks > 3, "{moved} {blinks}");
    s.engine.end(60.0);
}

/// It keeps its size: it never comes nearer.
#[test]
fn it_keeps_its_size() {
    for level in ["subtle", "unhinged"] {
        play("real-changing", level, (3440, 1440), (10, 20), 15, |_, t, real| {
            assert!(real.light.is_none_or(|zoom| zoom == 1.0), "{level} {t}: {:?}", real.light);
        });
    }
}

/// Another place for the eye in the middle of a visit: nothing of the old one is kept.
#[test]
fn a_new_layout_is_drawn_whole() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "odd");
    s.engine.give(Turn::new(small()));
    let i = s.find("real-changing").unwrap();
    s.engine.begin(i, 10.0);
    let frame = |s: &mut Stage, t: f64| s.engine.real(10.0 + t, (0.0, 0.0), (0.0, 0.0)).unwrap();
    (0..130).for_each(|k| drop(frame(&mut s, k as f64 / 10.0)));
    assert_eq!(frame(&mut s, 13.0).new, Some(Part::All));
    let old = frame(&mut s, 13.017);
    assert_ne!(old.new, Some(Part::All));
    s.engine.ctx.eye_box.as_mut().unwrap().0 += 2;
    let new = frame(&mut s, 13.034);
    assert_eq!((new.new, new.area.0), (Some(Part::All), old.area.0 + 2));
}

#[test]
fn without_a_big_eye_it_ends() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "odd");
    s.engine.give(Turn::new(small()));
    let i = s.find("real-glitch").unwrap();
    s.engine.begin(i, 10.0);
    assert!(s.engine.real(10.0, (0.0, 0.0), (0.0, 0.0)).is_some());
    s.engine.ctx.eye_box = None;
    // it keeps the place it had for this frame at most
    let gone = (0..3).any(|k| s.engine.real(10.1 + k as f64, (0.0, 0.0), (0.0, 0.0)).is_none());
    assert!(gone && s.engine.active().is_none());
}

/// Windows over the big eye or over the others: these are not drawn, their time runs on, and they
/// are drawn whole when they are seen again.
#[test]
fn what_windows_cover_is_not_drawn() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "unhinged");
    s.engine.give(Turn::new(small()));
    let i = s.find("real-changing").unwrap();
    s.engine.begin(i, 10.0);
    let frames = |s: &mut Stage, from: f64| -> Vec<Real> {
        (0..60).map(|k| s.engine.real(from + k as f64 / 60.0, (0.0, 0.0), (0.1, 0.0)).unwrap()).collect()
    };
    let free = frames(&mut s, 30.0);
    assert!(!free[0].others.is_empty() && free.iter().all(|r| !r.unseen));
    let drawn = |f: &[Real]| (f.iter().filter(|r| r.new.is_some()).count(), f.iter().flat_map(|r| &r.others).filter(|o| o.new.is_some()).count());
    let (big, others) = drawn(&free);
    assert!(big > 10 && others > 5, "{big} {others}");

    let cell = (10, 20);
    let over = |a: stareback::weird::scene::Area| Rect::of(a, cell);
    let (eye, places): (_, Vec<Rect>) = (over(free[0].area), free[0].others.iter().map(|o| over(o.area)).collect());
    s.engine.cover(&[eye]);
    let f = frames(&mut s, 31.0);
    assert!(drawn(&f).0 == 0 && drawn(&f).1 > 5 && f.iter().all(|r| !r.unseen), "the big one alone rests");
    s.engine.cover(&places);
    let f = frames(&mut s, 32.0);
    assert!(f[0].new == Some(Part::All), "all of it is drawn when it is back");
    assert!(drawn(&f).0 > 10 && drawn(&f).1 == 0, "the others alone rest");
    s.engine.cover(&[&places[..], &[eye]].concat());
    let f = frames(&mut s, 33.0);
    assert!(drawn(&f) == (0, 0) && f.iter().all(|r| r.unseen));
    let long = s.engine.real_long().unwrap();
    // covered until its last seconds: then it is where it would have been
    let t = 10.0 + long - 0.5;
    s.engine.cover(&[]);
    let real = s.engine.real(t, (0.0, 0.0), (0.1, 0.0)).unwrap();
    assert!(real.new == Some(Part::All) && real.others.iter().all(|o| !o.lit), "it is on its way back");
    // a hair of it shows: all of it is drawn
    s.engine.cover(&[Rect { w: eye.w - 1, ..eye }]);
    assert!(s.engine.real(t + 0.2, (0.0, 0.0), (0.1, 0.0)).unwrap().new.is_some());
}

/// Nobody sees the place of the big eye: no eye turns real, by chance or when asked for, and once it
/// is free it does not jump out at once.
#[test]
fn a_real_eye_waits_until_its_place_is_seen() {
    let mut s = Stage::new(3440, 1440, (10, 20), |c| c.weirdness = "unhinged");
    s.engine.give(Turn::new(small()));
    let whole = Rect { x: 0, y: 0, w: 3440, h: 1440 };
    let (r, c, h, w) = s.engine.ctx.eye_box.unwrap();
    let kind = |s: &Stage| s.engine.active().map(|m| m.name.starts_with("real-"));
    s.engine.cover(&[Rect::of((r, c, h, w), (10, 20))]);
    let (mut others, mut now) = (0, 10.0);
    for _ in 0..3600 {
        now += 1.0;
        s.engine.second(now, stage::when(), None);
        assert_ne!(kind(&s), Some(true), "a real eye nobody sees");
        others += kind(&s).is_some() as i32;
    }
    assert!(others > 0, "what is not at the big eye's place goes on");
    s.engine.cover(&[whole]);
    for k in 0..3600 {
        now += 1.0;
        s.engine.second(now, stage::when(), None);
        assert!(k < 120 || kind(&s).is_none(), "nothing begins while all is covered");
    }
    s.engine.cover(&[]);
    let mut first = None;
    for k in 0..900 {
        now += 1.0;
        s.engine.second(now, stage::when(), None);
        if first.is_none() && kind(&s).is_some() {
            first = Some(k);
        }
    }
    assert!(first.is_some_and(|k| k >= 1), "{first:?}");
}
