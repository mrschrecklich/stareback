//! The small eyes round the big one: where they are on real screens, where they look, and how they
//! come and grow over a day.
mod stage;

use stareback::cover::Rect;
use stareback::display::fit_font_size;
use stareback::font::Font;
use stareback::grid::{cell, hex, Grid, Loose};
use stareback::rng::Rng;
use stareback::views::{card_panel, content_size, hardware_panel, stats_panel, Layout};
use stareback::weird::scene::Area;
use stareback::weird::swarm::{Look, Size, Small, Swarm};
use stage::{when, Stage, SNAP};

const SCREENS: [(i32, i32); 4] = [(3440, 1440), (1920, 1080), (1366, 768), (640, 480)];

/// A swarm on a real screen: the font the program takes there, the content's true place.
struct Desk {
    size: (i32, i32), // columns, rows
    cell: (i32, i32),
    content: Area,
    eye: Area,
}

impl Desk {
    fn new((width, height): (i32, i32)) -> Desk {
        let info = stage::info();
        let hist = [50.0; 60];
        let panels = [card_panel(&info), hardware_panel(&info), stats_panel(&info, Some(&SNAP), &hist, &hist, &when())];
        let (w, h) = content_size(&info, &panels, true);
        let font = Font::new("DejaVu Sans Mono", None, 96.0, |m| fit_font_size(w, h, width, height, m)).unwrap();
        let size = (width / font.cw, height / font.ch);
        let lay = Layout::fit(size.0, size.1, &info, &panels, true);
        let (ew, eh) = stareback::views::logo_box(&info, true);
        Desk { size, cell: (font.cw, font.ch), content: (lay.row0, lay.col0, h, w), eye: (lay.row0, lay.col0, eh, ew) }
    }

    fn swarm(&self, mode: &str) -> Swarm {
        let cell = (self.cell.0 as f64, self.cell.1 as f64);
        Swarm::new(mode, self.size, self.content, Look { cell, accent: hex("#e95420"), bg: hex("#0b0e14") })
    }
}

/// How many (specks, drawn, shaded) can be seen.
fn seen(s: &Swarm) -> [usize; 3] {
    [Size::Speck, Size::Drawn, Size::Shaded].map(|k| s.eyes.iter().filter(|e| e.out && e.size == Some(k)).count())
}

fn apart(a: Area, b: Area, rows: i32, cols: i32) -> bool {
    a.0 >= b.0 + b.2 + rows || b.0 >= a.0 + a.2 + rows || a.1 >= b.1 + b.3 + cols || b.1 >= a.1 + a.3 + cols
}

#[test]
fn every_eye_keeps_its_distance_on_every_screen() {
    for screen in SCREENS {
        let d = Desk::new(screen);
        for mode in ["thousand", "few", "growing", "random"] {
            let mut s = d.swarm(mode);
            s.step(5.0, (0.0, 0.0), 2.0 * 86400.0, None, |_, _| ());
            println!("room {} {screen:?} {:?} cells of {:?}, {mode}: {:?}", d.size.0 * d.size.1 - d.content.2 * d.content.3, d.size, d.cell, seen(&s));
            let boxes: Vec<Area> = s.eyes.iter().map(Small::area).collect();
            for (i, a) in boxes.iter().enumerate() {
                assert!(a.0 >= 2 && a.1 >= 3 && a.0 + a.2 <= d.size.1 - 2 && a.1 + a.3 <= d.size.0 - 3, "{screen:?} {a:?}");
                for b in boxes[..i].iter().chain([&d.content, &d.eye]) {
                    assert!(apart(*a, *b, 2, 4), "{screen:?} {mode}: {a:?} {b:?}");
                }
            }
            let again: Vec<Area> = d.swarm(mode).eyes.iter().map(|e| e.full.area(e.pos)).collect();
            assert_eq!(boxes, again, "the same places every time");
        }
    }
}

#[test]
fn about_forty_on_the_big_screen_eight_as_few_and_the_bigger_ones_go_first() {
    let mut last = [99; 3];
    for screen in SCREENS {
        let d = Desk::new(screen);
        let mut s = d.swarm("thousand");
        s.step(5.0, (0.0, 0.0), 0.0, None, |_, _| ());
        let n = seen(&s);
        if screen.0 == 3440 {
            assert_eq!(n, [32, 6, 2]);
        }
        assert!((0..3).all(|k| n[k] <= last[k]), "{screen:?} {n:?}");
        assert!(n[2] == 0 || n[1] > n[2] && n[0] > n[1]);
        last = n;
        let mut few = d.swarm("few");
        few.step(5.0, (0.0, 0.0), 0.0, None, |_, _| ());
        assert_eq!(seen(&few).iter().sum::<usize>(), 8, "{screen:?}");
    }
    assert_eq!((last[1], last[2]), (0, 0));
    let mut s = Desk::new(SCREENS[0]).swarm("few");
    s.step(5.0, (0.0, 0.0), 0.0, None, |_, _| ());
    assert_eq!(seen(&s), [5, 2, 1]);
}

/// Steps until nothing moves; the cursor rests at `at`.
fn settle(s: &mut Swarm, now: &mut f64, at: (f64, f64)) {
    for _ in 0..40 {
        *now += 0.05;
        s.step(*now, at, 0.0, None, |_, _| ());
    }
}

#[test]
fn a_speck_looks_in_64_directions() {
    let d = Desk::new(SCREENS[0]);
    let mut s = d.swarm("thousand");
    let i = s.eyes.iter().position(|e| e.full == Size::Speck && !e.rebel).unwrap();
    let (r, c) = s.eyes[i].pos;
    let middle = ((c as f64 + 0.5) * d.cell.0 as f64, (r as f64 + 0.5) * d.cell.1 as f64);
    let reach = Font::new("DejaVu Sans Mono", None, 96.0, |_| 15).unwrap().speck().1;
    let (mut now, mut ways, mut places) = (0.0, std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for k in 0..720 {
        let a = k as f64 * std::f64::consts::PI / 360.0;
        settle(&mut s, &mut now, (middle.0 + 500.0 * a.cos(), middle.1 + 500.0 * a.sin()));
        let Some((_, (x, y))) = s.eyes[i].pupil() else { continue }; // it blinks
        assert!((x.hypot(y) - 1.0).abs() < 1e-6);
        let off = (y.atan2(x) - a).rem_euclid(std::f64::consts::TAU);
        assert!(off.min(std::f64::consts::TAU - off) < 0.052, "looks past the cursor by {off}");
        ways.insert(((y.atan2(x) / std::f64::consts::TAU * 64.0).round() as i32).rem_euclid(64));
        places.insert(((x * reach.0 * 4.0).round() as i32, (y * reach.1 * 4.0).round() as i32));
    }
    assert_eq!(ways.len(), 64);
    assert_eq!(places.len(), 64, "each of them is another place on the screen: {reach:?}");
}

/// Where an eye's middle is.
fn middle(d: &Desk, e: &Small) -> (f64, f64) {
    ((e.pos.1 as f64 + 0.5) * d.cell.0 as f64, (e.pos.0 as f64 + 0.5) * d.cell.1 as f64)
}

#[test]
fn the_smallest_are_shy() {
    let d = Desk::new(SCREENS[0]);
    let mut s = d.swarm("thousand");
    let (mut now, far) = (0.0, (3439.0, 1439.0));
    let i = s.eyes.iter().position(|e| e.full == Size::Speck && middle(&d, e).0 < 1500.0).unwrap();
    let at = middle(&d, &s.eyes[i]);
    settle(&mut s, &mut now, far);
    // near means shut, for as long as it is near; over it as well
    for off in [120.0, 0.0] {
        for _ in 0..200 {
            settle(&mut s, &mut now, (at.0 + off, at.1));
            assert!(s.eyes[i].pupil().is_none(), "it peeps at {now}");
        }
    }
    // everybody else within reach hides too, and nobody beyond it does for long
    let near = |e: &Small| (middle(&d, e).0 - at.0).hypot(middle(&d, e).1 - at.1);
    for e in s.eyes.iter().filter(|e| e.size == Some(Size::Speck) && near(e) < 169.0) {
        assert!(e.pupil().is_none());
    }
    let away: Vec<&Small> = s.eyes.iter().filter(|e| e.size == Some(Size::Speck) && near(e) > 171.0).collect();
    let open = away.iter().filter(|e| e.pupil().is_some()).count();
    assert!(open * 10 > away.len() * 9, "{open} of {} watch", away.len());
    // it waits a moment before it looks again
    let gone = now;
    let mut back = None;
    while now < gone + 8.0 && back.is_none() {
        s.step(now, far, 0.0, None, |_, _| ());
        back = s.eyes[i].pupil().map(|_| now - gone);
        now += 0.05;
    }
    assert!((0.5..6.0).contains(&back.unwrap()), "{back:?}");
}

/// Nobody only blinks: with a resting cursor and a moving one, each that is open looks elsewhere
/// now and then.
#[test]
fn no_eye_stands_still() {
    let d = Desk::new(SCREENS[0]);
    let mut s = d.swarm("thousand");
    s.recruit(400);
    type Picture = Vec<((i32, i32), char)>;
    let mut looks: Vec<std::collections::HashSet<Picture>> = vec![Default::default(); s.eyes.len()];
    let mut now = 0.0;
    while now < 24.0 {
        let next = s.step(now, (1700.0, 1430.0), 0.0, None, |i, e| {
            let mut cells: Vec<((i32, i32), char)> = e.grid().iter().map(|(p, c)| (p, c.ch)).collect();
            cells.sort();
            if let Some((_, (x, y))) = e.pupil() {
                cells.push((((x * 100.0) as i32, (y * 100.0) as i32), '*'));
            }
            looks[i].insert(cells);
        });
        now = next.max(now + 1.0 / 30.0);
    }
    // but for the shy ones the cursor is beside
    let near = |e: &Small| (middle(&d, e).0 - 1700.0).hypot(middle(&d, e).1 - 1430.0) < 171.0;
    for (e, l) in s.eyes.iter().zip(&looks).filter(|(e, _)| e.rebel && !near(e)) {
        // a blink alone is two pictures of a speck, and some more of a bigger one
        let least = if e.size == Some(Size::Speck) { 5 } else { 20 };
        assert!(l.len() >= least, "{:?} at {:?} shows {} pictures in 24 s", e.size, e.pos, l.len());
    }
    // the others follow
    let before: Vec<_> = s.eyes.iter().map(|e| e.pupil()).collect();
    settle(&mut s, &mut now, (1700.0, 0.0));
    let same = s.eyes.iter().zip(&before).filter(|(e, b)| !e.rebel && b.is_some() && e.pupil() == **b).count();
    assert_eq!(same, 0);
}

#[test]
fn a_click_shuts_the_eye_it_hits() {
    let d = Desk::new(SCREENS[0]);
    let mut s = d.swarm("thousand");
    let mut now = 0.0;
    settle(&mut s, &mut now, (0.0, 0.0));
    for size in [Size::Drawn, Size::Shaded] {
        let i = s.eyes.iter().position(|e| e.full == size).unwrap();
        let at = middle(&d, &s.eyes[i]);
        // a blink would look the same
        let lids = |s: &Swarm| s.eyes[i].grid().iter().filter(|(_, c)| c.ch == '@' || c.ch == '#').count();
        settle(&mut s, &mut now, at);
        assert!(s.click(now, at));
        s.step(now + 0.05, at, 0.0, None, |_, _| ());
        s.step(now + 0.2, at, 0.0, None, |_, _| ());
        assert_eq!(lids(&s), 0, "{size:?} is shut");
        now += 6.0;
        settle(&mut s, &mut now, at);
        now += 0.3; // a blink is over
        settle(&mut s, &mut now, at);
        assert!(lids(&s) > 0, "{size:?} is open again");
    }
    assert!(!s.click(now, (-500.0, -500.0)));
}

#[test]
fn eyes_glide_each_with_its_own_delay_and_then_rest() {
    let mut s = Desk::new(SCREENS[0]).swarm("thousand");
    s.step(1.0, (0.0, 700.0), 0.0, None, |_, _| ());
    let looks = |s: &Swarm| -> Vec<f64> { s.eyes.iter().filter(|e| !e.rebel).filter_map(|e| e.pupil()).map(|p| p.1 .0).collect() };
    let mut now = 1.0;
    settle(&mut s, &mut now, (0.0, 700.0));
    assert!(looks(&s).iter().all(|x| *x < 0.0));
    now += 0.05;
    let next = s.step(now, (3439.0, 700.0), 0.0, None, |_, _| ());
    assert_eq!(next, now, "it wants the next frame at once");
    let mut on_the_way: Vec<i32> = looks(&s).iter().map(|x| (x * 50.0) as i32).collect();
    on_the_way.sort_unstable();
    on_the_way.dedup();
    assert!(on_the_way.len() > 8, "{on_the_way:?}");
    let mut moved = 0;
    let mut late = 0;
    for k in 0..200 {
        now += 0.05;
        s.step(now, (3439.0, 700.0), 0.0, None, |_, _| if k < 60 { moved += 1 } else { late += 1 });
    }
    assert!(looks(&s).iter().all(|x| *x > 0.0));
    assert!(moved > 100 && late < 8 * 60, "{moved} {late}"); // only blinks and glances are left
}

#[test]
fn growing_starts_with_none_and_never_makes_two_changes_at_once() {
    let d = Desk::new(SCREENS[0]);
    let mut s = d.swarm("growing");
    let sizes = |s: &Swarm| s.eyes.iter().map(|e| e.size).collect::<Vec<_>>();
    let mut before = sizes(&s);
    let (mut changes, mut last_at, mut grown) = (0, -99.0, 0);
    for k in 0..90_000 {
        let uptime = 10.0 + k as f64;
        s.step(k as f64, (100.0, 100.0), uptime, None, |_, _| ());
        let after = sizes(&s);
        let new: Vec<usize> = (0..after.len()).filter(|&i| after[i] != before[i]).collect();
        assert!(new.len() <= 1 && (uptime > 600.0 || new.is_empty()));
        for i in new {
            assert!(k as f64 - last_at >= 4.0);
            assert!(after[i] > before[i] && after[i] <= Some(s.eyes[i].full));
            // one step up at a time: nothing, speck, drawn, shaded
            let rank = |v: Option<Size>| v.map_or(0, |v| v as i32 + 1);
            assert_eq!(rank(after[i]), rank(before[i]) + 1);
            grown += before[i].is_some() as i32;
            (changes, last_at) = (changes + 1, k as f64);
        }
        if k == 43_200 {
            let n = seen(&s);
            assert!(n[0] + n[1] + n[2] > 15 && n != [32, 6, 2], "half a day: {n:?}");
        }
        before = after;
    }
    assert_eq!((changes, grown), (50, 10));
    assert_eq!(seen(&s), [32, 6, 2]);
    // many due at once, as after a night in standby: they still take turns
    let mut s = d.swarm("growing");
    s.step(0.0, (0.0, 0.0), 700.0, None, |_, _| ());
    let some = seen(&s)[0];
    let mut n = 0;
    for k in 1..100 {
        s.step(k as f64 * 0.05, (0.0, 0.0), 80_000.0, None, |_, _| ());
        n = seen(&s).iter().sum();
    }
    assert!((some + 1..=some + 2).contains(&n), "in five seconds: {some} to {n}");
    // but a program started late in the day begins with all it should have
    let mut s = d.swarm("growing");
    s.step(0.0, (0.0, 0.0), 2.0 * 86400.0, None, |_, _| ());
    assert_eq!(seen(&s), [32, 6, 2]);
}

#[test]
fn a_grown_eye_opens_slowly() {
    let mut s = Desk::new(SCREENS[0]).swarm("growing");
    s.step(0.0, (0.0, 0.0), 0.0, None, |_, _| ());
    assert_eq!(seen(&s), [0, 0, 0]);
    s.step(1.0, (0.0, 0.0), 1000.0, None, |_, _| ());
    let one = |s: &Swarm| s.eyes.iter().position(|e| e.out);
    let i = one(&s).expect("the first one has come");
    assert!(s.eyes[i].pupil().is_none() && s.eyes[i].grid().len() == 3, "shut at first");
    s.step(1.5, (0.0, 0.0), 1000.0, None, |_, _| ());
    assert!(s.eyes[i].pupil().is_none());
    s.step(2.5, (0.0, 0.0), 1000.0, None, |_, _| ());
    assert!(s.eyes[i].pupil().is_some() && s.eyes[i].grid().len() == 2);
}

#[test]
fn at_random_they_come_and_go_one_at_a_time() {
    let mut counts = std::collections::BTreeSet::new();
    let mut starts = std::collections::BTreeSet::new();
    for seed in 0..6 {
        let mut s = Desk::new(SCREENS[0]).swarm("random");
        s.wander(Rng::new(seed), None);
        s.step(0.0, (0.0, 0.0), 0.0, None, |_, _| ());
        let out = |s: &Swarm| s.eyes.iter().map(|e| e.out).collect::<Vec<_>>();
        let mut before = out(&s);
        starts.insert(s.here());
        assert_eq!(s.here(), seen(&s).iter().sum::<usize>());
        for k in 1..4 * 3600 {
            let (mut told, n) = (vec![], s.here());
            s.step(k as f64, (100.0, 100.0), 0.0, None, |i, _| told.push(i));
            assert!(s.here().abs_diff(n) <= 1);
            let after = out(&s);
            let new: Vec<usize> = (0..after.len()).filter(|&i| after[i] != before[i]).collect();
            assert!(new.len() <= 2, "one may shut while another opens");
            for i in new {
                assert!(told.contains(&i), "the screen is told");
                assert!(after[i] || s.eyes[i].grid().is_empty() && s.eyes[i].pupil().is_none());
            }
            counts.insert(s.here());
            before = after;
        }
    }
    assert!(starts.len() > 3, "{starts:?}");
    assert!(counts.contains(&0) && counts.contains(&40) && counts.len() == 41, "{counts:?}");
}

/// The setting itself: any number at the start, which stays when the panel gets another size, and
/// nobody comes or goes while a scene hushes them.
#[test]
fn the_setting_random_reaches_the_eyes() {
    let mut starts = std::collections::BTreeSet::new();
    for seed in 0..8 {
        let mut s = desk("random");
        s.engine.ctx.rng = Rng::new(seed);
        let content = (s.layout.row0, s.layout.col0, 20, 100);
        let (info, size, cell) = (stage::info(), (s.cols, s.rows), (s.cw, s.ch));
        let place = |s: &mut Stage, content| {
            s.engine.place(&info, size, cell, None, content);
            let swarm = s.engine.ctx.swarm.as_mut().unwrap();
            swarm.step(0.0, (0.0, 0.0), 0.0, None, |_, _| ());
            swarm.here()
        };
        s.engine.ctx.swarm = None;
        let n = place(&mut s, content);
        assert_eq!(place(&mut s, (content.0, content.1, 21, 101)), n);
        starts.insert(n);
        let swarm = s.engine.ctx.swarm.as_mut().unwrap();
        swarm.shut = true;
        for k in 1..100 {
            swarm.step(k as f64 * 10.0, (0.0, 0.0), 0.0, None, |_, _| ());
        }
        assert_eq!(swarm.here(), n);
        assert!(swarm.rebels() <= n);
        swarm.shut = false;
        swarm.step(2000.0, (0.0, 0.0), 0.0, None, |_, _| ());
        assert_eq!(swarm.here().abs_diff(n), 1, "another number than before");
    }
    assert!(starts.len() > 4, "{starts:?}");
}

/// Where only one eye fits, a new number is always the other one of two.
#[test]
fn a_single_eye_comes_and_goes_too() {
    let look = Look { cell: (12.0, 24.0), accent: hex("#e95420"), bg: hex("#0b0e14") };
    let mut s = Swarm::new("random", (9, 5), (0, 0, 0, 0), look);
    s.wander(Rng::new(1), None);
    assert_eq!(s.eyes.len(), 1);
    let (mut last, mut since) = (None, 0);
    for k in 0..4 * 3600 {
        s.step(k as f64, (0.0, 0.0), 0.0, None, |_, _| ());
        if last != Some(s.here()) {
            (last, since) = (Some(s.here()), k);
        }
        assert!(k - since <= 421, "it changes every time");
    }
}

/// It shuts its lids before it is gone, and leaves at once where a window hides it.
#[test]
fn an_eye_that_goes_shuts_its_lids_first() {
    for covered in [false, true] {
        let mut s = Desk::new(SCREENS[0]).swarm("random");
        s.wander(Rng::new(3), Some(40));
        s.step(0.0, (0.0, 0.0), 0.0, None, |_, _| ());
        assert_eq!(seen(&s), [32, 6, 2]);
        if covered {
            s.solid = vec![Rect { x: 0, y: 0, w: 3440, h: 1440 }];
        }
        let mut t = 0.0;
        while s.here() == 40 {
            t += 0.1;
            s.step(t, (0.0, 0.0), 0.0, None, |_, _| ());
        }
        assert!((60.0..421.0).contains(&t));
        assert_eq!(seen(&s).iter().sum::<usize>(), 40, "still to be seen, or not looked at");
        s.solid.clear();
        let mut gone = 0.0;
        while seen(&s).iter().sum::<usize>() == 40 {
            gone += 0.05;
            s.step(t + gone, (0.0, 0.0), 0.0, None, |_, _| ());
        }
        assert!(if covered { gone < 0.1 } else { (1.0..2.2).contains(&gone) }, "{covered} {gone}");
    }
}

/// Text in the place of an eye of any size: the eye goes, and comes back a second later.
#[test]
fn eyes_of_every_size_step_aside_for_text() {
    let mut s = Desk::new(SCREENS[0]).swarm("thousand");
    s.step(0.0, (0.0, 0.0), 0.0, None, |_, _| ());
    for size in [Size::Speck, Size::Drawn, Size::Shaded] {
        let i = s.eyes.iter().position(|e| e.size == Some(size)).unwrap();
        let (r, c, h, w) = s.eyes[i].area();
        let at = 100.0 * (1 + size as i32) as f64;
        let mut text = Grid::new();
        text.set((r + h - 1, c + w), 'x', hex("#ffffff")); // right beside its corner
        let mut called = vec![];
        s.step(at, (0.0, 0.0), 0.0, Some(&text), |n, e| if !e.out { called.push(n) });
        assert_eq!(called, [i], "only this one goes");
        assert!(s.eyes[i].grid().is_empty() && s.eyes[i].pupil().is_none());
        s.step(at + 0.5, (0.0, 0.0), 0.0, None, |_, _| ());
        assert!(!s.eyes[i].out, "it does not flicker behind moving text");
        s.step(at + 1.1, (0.0, 0.0), 0.0, None, |_, _| ());
        s.step(at + 2.0, (0.0, 0.0), 0.0, None, |_, _| ());
        assert!(s.eyes[i].out && !s.eyes[i].grid().is_empty());
    }
}

// --- the scenes that use them -------------------------------------------------------------------------

/// `crowds` tells the renderer, which else asks them only three times a second, exactly when one of them is in the way.
#[test]
fn an_eye_in_the_way_is_noticed_at_once() {
    let mut s = Stage::new(3440, 1440, (12, 24), |c| c.eyes = "thousand");
    let mut now = 5.0;
    s.engine.ctx.swarm.as_mut().unwrap().step(now, (0.0, 0.0), 0.0, None, |_, _| ());
    let (r, c, h, w) = s.engine.ctx.swarm.as_ref().unwrap().eyes.iter().find(|e| e.out && e.size == Some(Size::Drawn)).unwrap().area();
    assert!(!s.engine.crowds(&Grid::new()));
    for (r, c, hit) in [(r, c - 1, true), (r + h - 1, c + w, true), (r, c - 2, false), (r - 1, c, false), (r + h, c, false)] {
        let mut g = Grid::new();
        g.set((r, c), 'x', hex("#ffffff"));
        assert_eq!(s.engine.crowds(&g), hit, "{r}, {c}");
        let out = |s: &Swarm| s.eyes.iter().filter(|e| e.out).count();
        let sw = s.engine.ctx.swarm.as_mut().unwrap();
        let before = out(sw);
        now += 0.1;
        sw.step(now, (0.0, 0.0), 0.0, Some(&g), |_, _| ());
        assert_eq!(out(sw), before - hit as usize, "as the step itself finds");
        settle(sw, &mut now, (0.0, 0.0)); // and it comes back
        assert_eq!(out(sw), before);
        sw.step(now, (0.0, 0.0), 0.0, Some(&g), |_, _| ());
        assert!(!s.engine.crowds(&g), "it has stepped aside");
        settle(s.engine.ctx.swarm.as_mut().unwrap(), &mut now, (0.0, 0.0));
    }
}

/// The same for a letter between the cells: in the way exactly if one of the cells it touches is.
#[test]
fn a_loose_letter_is_in_the_way_where_its_cells_are() {
    let mut s = Stage::new(3440, 1440, (12, 24), |c| c.eyes = "thousand");
    s.engine.ctx.swarm.as_mut().unwrap().step(5.0, (0.0, 0.0), 0.0, None, |_, _| ());
    let (mut hits, mut misses) = (0, 0);
    for e in s.engine.ctx.swarm.as_ref().unwrap().eyes.iter().filter(|e| e.out) {
        let (r, c, h, w) = e.area();
        for row in [r - 2, r - 1, r, r + h - 1, r + h] {
            for col in [c - 3, c - 2, c - 1, c + w, c + w + 1] {
                for (dr, dc) in [(0.0, 0.0), (0.3, 0.0), (0.0, 0.3), (0.5, 0.7)] {
                    let l = Loose { row: row as f64 + dr, col: col as f64 + dc, v: cell('x', hex("#ffffff")) };
                    let cells: Vec<_> = l.under().collect();
                    let want = e.hit(|pos| cells.contains(&pos));
                    assert_eq!(e.touched([&l].into_iter()), want, "{:?}: {}, {}", e.area(), l.row, l.col);
                    *(if want { &mut hits } else { &mut misses }) += 1;
                }
            }
        }
    }
    assert!(hits > 100 && misses > 100, "{hits}, {misses}");
}

fn desk(eyes: &'static str) -> Stage {
    Stage::new(3440, 1440, (12, 24), |c| c.eyes = eyes)
}

/// How many cells of the shaded and drawn eyes are lit, and how many pupils there are.
fn open(s: &Swarm) -> (usize, usize) {
    let big = s.eyes.iter().filter(|e| e.size > Some(Size::Speck));
    (big.map(|e| e.grid().len()).sum(), s.eyes.iter().filter(|e| e.pupil().is_some()).count())
}

#[test]
fn a_scene_that_hushes_them_makes_all_go_and_come_back() {
    let mut s = desk("thousand");
    let i = s.find("angel").unwrap();
    s.play(i, [0.0, 0.5, 0.9], |stage, _| {
        let swarm = stage.engine.ctx.swarm.as_ref().unwrap();
        assert!(swarm.eyes.iter().all(|e| !e.out && e.grid().is_empty() && e.pupil().is_none()));
    });
    let swarm = s.engine.ctx.swarm.as_mut().unwrap();
    for k in 0..40 {
        swarm.step(100.0 + k as f64 * 0.05, (0.0, 0.0), 0.0, None, |_, _| ());
    }
    assert!(swarm.eyes.iter().all(|e| e.out));
}

#[test]
fn synchrony_shuts_every_size_three_times_and_then_nobody_blinks() {
    for name in ["synchrony", "ten-thousand"] {
        let mut s = desk("thousand");
        let i = s.find(name).unwrap();
        assert!(s.engine.scenes[i].ready(&s.engine.ctx));
        s.engine.ctx.swarm.as_mut().unwrap().step(9.0, (1700.0, 10.0), 0.0, None, |_, _| ());
        s.engine.begin(i, 10.0);
        let swarm = s.engine.ctx.swarm.as_mut().unwrap();
        let (mut shut, mut was) = (0, false);
        for k in 0..100 {
            swarm.step(10.0 + k as f64 * 0.05, (1700.0, 10.0), 0.0, None, |_, _| ());
            let (cells, pupils) = open(swarm);
            let all = pupils == 0 && cells < 250;
            shut += (all && !was) as i32;
            was = all;
        }
        assert_eq!(shut, 3, "{name}");
        let calm: Vec<usize> = (0..700)
            .map(|k| {
                swarm.step(15.0 + k as f64 * 0.05, (1700.0, 10.0), 0.0, None, |_, _| ());
                open(swarm).1
            })
            .collect();
        assert!(calm[20..].windows(2).all(|n| n[0] == n[1]), "{name}: a speck blinks in the calm");
    }
}

#[test]
fn the_rival_counts_the_eyes_that_look_at_you_and_the_others_still_follow() {
    let mut s = desk("thousand");
    let i = s.find("rival").unwrap();
    assert!(!s.engine.scenes[i].ready(&s.engine.ctx) || s.engine.ctx.swarm.as_ref().unwrap().rebels() > 1);
    let swarm = s.engine.ctx.swarm.as_mut().unwrap();
    swarm.step(1.0, (0.0, 0.0), 0.0, None, |_, _| ());
    swarm.recruit(5);
    assert_eq!(swarm.rebels(), 5);
    let mut now = 1.0;
    settle(swarm, &mut now, (10.0, 10.0));
    for e in swarm.eyes.iter().filter(|e| e.rebel) {
        // at you, not into the corner where the cursor is
        assert!(e.pupil().is_none_or(|(_, g)| g.0.hypot(g.1) <= 1.0));
    }
    assert!(s.engine.scenes[i].ready(&s.engine.ctx));
    s.play(i, [0.5], |_, shot| {
        let words: String = shot.text.iter().map(|(_, v)| v.ch).collect();
        assert!(words.contains("5of") || words.contains("5.") || words.contains('5'), "{words}");
    });
    let swarm = s.engine.ctx.swarm.as_mut().unwrap();
    swarm.recruit(400);
    assert_eq!(swarm.rebels(), swarm.eyes.len() * 2 / 5, "so the others still follow the cursor");
    assert!(swarm.rebels() > 5);
}

/// Eyes under a window stand still, the others do not; when it is gone they are drawn at once and look
/// at the cursor soon.
#[test]
fn eyes_under_a_window_rest() {
    let d = Desk::new(SCREENS[0]);
    let mut s = d.swarm("thousand");
    s.eyes.iter_mut().for_each(|e| e.rebel = false);
    let mut now = 0.0;
    settle(&mut s, &mut now, (1700.0, 0.0));
    assert!(s.seen());
    // the left half of the screen
    s.solid = vec![Rect { x: 0, y: 0, w: 1720, h: 1440 }];
    let under = |e: &Small| (e.area().1 + e.area().3) * d.cell.0 <= 1720;
    let mut moved = std::collections::HashSet::new();
    for k in 0..200 {
        s.step(now + k as f64 * 0.05, (1700.0, 1430.0), 0.0, None, |i, _| _ = moved.insert(i));
    }
    now += 10.0;
    assert!(s.eyes.iter().any(under) && s.seen());
    for (i, e) in s.eyes.iter().enumerate().filter(|(_, e)| e.size.is_some()) {
        assert_eq!(moved.contains(&i), !under(e), "{:?}", e.pos);
    }
    s.solid = vec![Rect { x: 0, y: 0, w: 3440, h: 1440 }];
    assert!(!s.seen());
    s.step(now, (0.0, 0.0), 0.0, None, |_, _| panic!("nobody sees it"));
    s.solid.clear();
    let mut back = std::collections::HashSet::new();
    s.step(now + 60.0, (1700.0, 1430.0), 0.0, None, |i, _| _ = back.insert(i));
    assert_eq!(back.len(), s.eyes.iter().filter(|e| e.size.is_some()).count(), "all are drawn at once");
}
