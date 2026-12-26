//! How the character eye turns into the real one and back: clips made
//! in Blender, played on this wallpaper's own cells.
//!
//! Places are in the clips' pixels from the eye's centre (`u` right, `v` down), where the eye box is
//! 430 wide; `Field` knows the cells there.
use super::gaze::Gaze;
use super::lens::{Lens, Light, Part, Person, Pose, Room, Shot, Made, COARSE, FINE};
use super::pack::{Error, Frame, Pack, H, W};
use super::{keys, soft};
use crate::eye::{shades, Events, Eye, EyeShape, Hurt, GREYS};
use crate::grid::{Area, Colour, Grid};
use crate::rng::Rng;
use crate::weird::scene::Ctx;

pub const FPS: f64 = 30.0; // the clips'
const GRAIN: f64 = 1.0 / 12.0; // seconds between two whole pictures while it only lives
const SOON: f64 = 0.004; // a frame that comes so much too early is on time
const LIDS: f64 = 0.004; // the lids moved
const AHEAD: usize = 12; // frames of a clip that are decoded before they are due
const REACH: (f64, f64) = (700.0, 450.0); // of the field, each way
const RAMP: &[u8] = b" .:-=+*#%@";
const SCRAPS: &[u8] = b"#%@/\\|=+";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Glitch,
    Changing,
    Birth,
    Hatching,
}

/// A part of what happens, each with its length in seconds.
#[derive(Clone, Debug)]
enum Step {
    /// This stretch of a clip: name, from, to.
    Clip(&'static str, f64, f64),
    /// The characters thin out, without a glitch.
    Change(f64),
    /// It is real and lives; at these times something happens to it.
    Live(f64, Vec<(f64, &'static str)>),
    /// A quick glitch back; so much has been taken before.
    Back(f64),
}

const BACK: f64 = 2.6;
const FADE: f64 = 110.0; // of the clips' pixels, from full light to none at the panel

impl Step {
    fn long(&self) -> f64 {
        match self {
            Step::Clip(_, a, b) => b - a,
            Step::Change(s) | Step::Live(s, _) => *s,
            Step::Back(_) => BACK,
        }
    }
}

/// A strip across the eye that slips sideways: in cells from the middle, half cells high.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tear {
    pub row: i32,
    pub halves: i32,
    pub by: i32,
}

/// What a frame shows. Outside `area` (row, col, height, width) nothing changes.
pub struct Real {
    pub new: Option<Part>, // of the light; without `Part::All` the cells and the cover are left out
    pub cells: Grid, // of the eye's layer
    pub area: Area,
    pub cover: Vec<bool>, // per cell of the area: no light here
    pub light: Option<f64>, // there is a tile, this much enlarged
    pub tears: Vec<Tear>,
    pub gaze: (f64, f64), // the character eye's yaw and pitch, to go on from
    pub others: Vec<Other>,
    pub unseen: bool, // windows cover all of it, and of the others
}

/// Another real eye, only light, somewhere in the dark.
#[derive(Clone, Debug)]
pub struct Other {
    pub area: Area,
    pub centre: (f64, f64),         // on the wallpaper, in pixels
    pub unit: f64,
    pub lit: bool,
    pub new: Option<Part>, // of its tile
}

/// It opens and shuts again while the big one lives: seconds into that.
struct Company {
    lens: Lens,
    gaze: Gaze,
    from: f64,
    to: f64,
    shown: Other,
    pace: Pace,
    there: f64, // the share of its light that is seen
    hurt: Hurt,
    frame: u64, // for its grain
    lid: f64,   // how far it was shut last
    skin: f64,  // and when all of it was drawn last
}

impl Company {
    /// If it is there `at` seconds into the big one's life or a moment later: how far it is shut,
    /// and whether its lids move about now.
    fn soon(&self, now: f64, at: f64) -> Option<(&Gaze, f64, bool)> {
        let moves = at < self.from + 1.5 || at > self.to - 1.4 || now < self.hurt.until() || self.gaze.blinks();
        (self.from - 0.7 <= at && at < self.to).then_some((&self.gaze, self.lid, moves))
    }
}

/// When an eye was drawn last, and how it stood.
#[derive(Clone, Copy)]
struct Pace {
    whole: f64,
    gaze: (f64, f64, f64),
}

impl Default for Pace {
    fn default() -> Pace {
        Pace { whole: f64::NEG_INFINITY, gaze: (f64::NAN, 0.0, 0.0) }
    }
}

impl Pace {
    /// What is to be drawn at `now`: all of it every `every` seconds, between that the ball if it moved.
    fn part(&mut self, now: f64, every: f64, gaze: (f64, f64, f64)) -> Option<Part> {
        let old = self.gaze;
        let still = (old.0 - gaze.0).abs() < 0.05 && (old.1 - gaze.1).abs() < 0.05 && (old.2 - gaze.2).abs() < 0.004;
        let part = if now >= self.whole + every - SOON {
            self.whole = now;
            Part::All
        } else if still {
            return None;
        } else {
            Part::Ball
        };
        self.gaze = gaze;
        Some(part)
    }
}

/// The cells around the eye.
struct Field {
    r0: i32,
    c0: i32,
    rows: usize,
    cols: usize,
    edge: i32, // no character from this column on: the panel's
    dark: f64, // the panel's left edge from the eye's centre, in the clips' pixels: no light from there on
    unit: f64, // the wallpaper's pixels for one of the clips'
    cu: Vec<f64>,
    cv: Vec<f64>,
    size: (f64, f64), // of a cell
    n: [Vec<f64>; 3], // ranks 0..1 in random patches, single cells, other patches
    rank: Vec<f64>,   // which cell falls to the characters when: 0 the rim, 1 the iris
    far: Vec<f64>,
}

type Tile = (Vec<usize>, Vec<usize>, Vec<f32>);

fn ranks(v: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..v.len()).collect();
    order.sort_by(|a, b| v[*a].total_cmp(&v[*b]));
    let mut out = vec![0.0; v.len()];
    order.iter().enumerate().for_each(|(k, i)| out[*i] = k as f64 / v.len() as f64);
    out
}

impl Field {
    fn new(ctx: &Ctx) -> Option<Field> {
        let (er, ec, eh, ew) = ctx.eye_box?;
        let (cw, ch) = (ctx.cw as f64, ctx.ch as f64);
        let unit = ew as f64 * cw / 430.0;
        let size = (cw / unit, ch / unit);
        let (mid_c, mid_r) = (ec as f64 + ew as f64 / 2.0, er as f64 + eh as f64 / 2.0);
        let (c0, c1) = ((mid_c - REACH.0 / size.0).floor() as i32, (mid_c + REACH.0 / size.0).ceil() as i32);
        let (r0, r1) = ((mid_r - REACH.1 / size.1).floor() as i32, (mid_r + REACH.1 / size.1).ceil() as i32);
        let (rows, cols) = ((r1 - r0) as usize, (c1 - c0) as usize);
        let cu: Vec<f64> = (c0..c1).map(|c| (c as f64 + 0.5 - mid_c) * size.0).collect();
        let cv: Vec<f64> = (r0..r1).map(|r| (r as f64 + 0.5 - mid_r) * size.1).collect();
        let beside = ctx.panel.1 >= ec + ew;
        let edge = if beside { ctx.panel.1 } else { ec + ew + 1 };
        let dark = if beside { (edge as f64 - mid_c) * size.0 } else { f64::INFINITY };
        let mut rng = Rng::new(40);
        let mut noise = |patches: bool| {
            let one: Vec<f64> = (0..rows * cols).map(|_| rng.random()).collect();
            let wide = |i: usize| {
                let row = i / cols * cols;
                (i.saturating_sub(3).max(row)..(i + 4).min(row + cols)).map(|k| one[k]).sum::<f64>() / 7.0
            };
            ranks(&if patches { (0..one.len()).map(|i| wide(i) * 0.65 + one[i] * 0.35).collect() } else { one.clone() })
        };
        let n = [noise(true), noise(false), noise(true)];
        let at = |i: usize| (cu[i % cols], cv[i / cols]);
        let far: Vec<f64> = (0..rows * cols).map(|i| (at(i).0 / 1.62).hypot(at(i).1) / 235.0).collect();
        let near: Vec<usize> = (0..rows * cols).filter(|&i| (at(i).0 / 1.5).hypot(at(i).1) < 235.0).collect();
        let fall: Vec<f64> = near.iter().map(|&i| 1.0 - (0.68 * far[i].clamp(0.0, 1.0) + 0.32 * n[0][i]).clamp(0.0, 1.0)).collect();
        let mut rank: Vec<f64> = (0..rows * cols).map(|i| 0.6 * (1.0 - (far[i] - 0.9) / 0.8).clamp(0.0, 1.0) * 0.5 * n[0][i]).collect();
        ranks(&fall).iter().zip(&near).for_each(|(v, i)| rank[*i] = *v);
        Some(Field { r0, c0, rows, cols, edge, dark, unit, cu, cv, size, n, rank, far })
    }

    fn len(&self) -> usize {
        self.rows * self.cols
    }

    fn at(&self, i: usize) -> (f64, f64) {
        (self.cu[i % self.cols], self.cv[i / self.cols])
    }

    /// The share of the light that is left beside the panel: a round edge, like the light's own.
    fn fade(&self, u: f64, v: f64) -> f64 {
        if self.dark == f64::INFINITY {
            return 1.0;
        }
        let round = (1.0 - (v / 340.0).powi(2)).max(0.0).sqrt();
        soft(0.0, FADE, self.dark * (0.3 + 0.7 * round) - u)
    }

    /// For a tile that is this much enlarged: the cell of each column, of each row (their sum is the
    /// cell's number), and the light the panel leaves of each pixel.
    fn tile(&self, zoom: f64) -> Tile {
        let at = |i: usize, n: usize| (i as f64 + 0.5 - n as f64 / 2.0) * 2.0 * zoom;
        let mid = (self.cu.iter().position(|u| *u >= 0.0).unwrap_or(0), self.cv.iter().position(|v| *v >= 0.0).unwrap_or(0));
        let cols = (0..W).map(|x| self.cell(at(x, W), self.cv[mid.1]).map_or(usize::MAX, |i| i % self.cols)).collect();
        let rows = (0..H).map(|y| self.cell(self.cu[mid.0], at(y, H)).map_or(usize::MAX, |i| i / self.cols * self.cols)).collect();
        let fade = (0..W * H).map(|i| self.fade(at(i % W, W), at(i / W, H)) as f32).collect();
        (cols, rows, fade)
    }

    /// The cell a place is in.
    fn cell(&self, u: f64, v: f64) -> Option<usize> {
        let c = (u - self.cu[0]) / self.size.0 + 0.5;
        let r = (v - self.cv[0]) / self.size.1 + 0.5;
        (c >= 0.0 && r >= 0.0 && (c as usize) < self.cols && (r as usize) < self.rows).then(|| r as usize * self.cols + c as usize)
    }
}

/// The characters of a frame, and where the light may show: in cells without one.
struct Page {
    cells: Grid,
    see: Vec<f32>,
}

impl Page {
    fn new(f: &Field) -> Page {
        Page { cells: Grid::with_room(f.r0, f.c0, f.rows as i32, f.cols as i32), see: vec![1.0; f.len()] }
    }

    fn put(&mut self, f: &Field, r: i32, c: i32, ch: u8, colour: Colour, see: f32) {
        if r < 0 || c < 0 || r >= f.rows as i32 || c >= f.cols as i32 || c + f.c0 >= f.edge {
            return;
        }
        let i = r as usize * f.cols + c as usize;
        self.see[i] = self.see[i].min(see);
        if ch != b' ' {
            self.cells.set((r + f.r0, c + f.c0), ch as char, colour);
        }
    }

    fn put_at(&mut self, f: &Field, i: usize, ch: u8, colour: Colour) {
        self.put(f, (i / f.cols) as i32, (i % f.cols) as i32, ch, colour, 0.0);
    }

    /// The character eye, where `here` says so.
    fn eye(&mut self, f: &Field, g: &Grid, here: impl Fn(usize) -> bool) {
        for ((r, c), v) in g.iter() {
            let (y, x) = (r - f.r0, c - f.c0);
            if y >= 0 && x >= 0 && (x as usize) < f.cols && (y as usize) < f.rows {
                let i = y as usize * f.cols + x as usize;
                if here(i) {
                    self.see[i] = 0.0;
                    self.cells.put((r, c), v);
                }
            }
        }
    }
}

/// The light of a frame, before it is computed.
struct Glow {
    gain: f64,
    zoom: f64,
    grain: f32,
    veil: Option<Box<dyn Fn(f64, f64) -> f64>>,
}

const GLOW: Glow = Glow { gain: 1.5, zoom: 1.0, grain: 0.42, veil: None };

/// How the eye stands in this frame.
#[derive(Clone, Debug)]
struct Stand {
    yaw: f64,
    pitch: f64,
    shut: f64,
    pupil: f64,
    pose: Pose,
}

pub struct Turn {
    pack: Pack,
    lens: Lens,
    room: Later,
    pace: Pace,
    page: Option<(usize, f64)>, // the step and the event of the last whole frame
    shot: Option<Shot>,         // its light
    zoom: f32,                  // of the veil the lens has; NAN: another one is needed
    lived: f64,                 // seconds of the step so far
    tears: Vec<Tear>,
    edge: (f32, Tile), // what the cells and the panel do to a tile of this zoom
    hurt: Hurt,
    field: Option<Field>,
    placed: (Option<Area>, i32, (i32, i32)), // the eye's box, the panel's left column, a cell
    eye: Eye,
    accent: [Colour; 4],
    gaze: Gaze,
    steps: Vec<Step>,
    was_live: bool,
    off: (f64, f64, f64), // what is left of the last live gaze, and since when
    count: u64,
    cracks: Vec<(i32, i32, f64, u8)>,
    company: Vec<Company>,
}

/// The person and the light for this time, or those the settings ask for.
fn choose(ctx: &mut Ctx) -> (Person, Light) {
    let odd = ctx.level >= 2;
    let mut who = [Person::Amber, Person::Blue, Person::Dark, Person::Black][ctx.rng.weighted(&[4.0, 2.5, 2.5, if odd { 1.0 } else { 0.0 }])];
    let mut light = if (7..19).contains(&ctx.wall.hour) { Light::Day } else { Light::Night };
    if odd && ctx.rng.random() < if ctx.level == 4 { 0.3 } else { 0.15 } {
        light = Light::Infrared;
    }
    match ctx.look.0 {
        "amber" => who = Person::Amber,
        "blue" => who = Person::Blue,
        "dark" => who = Person::Dark,
        "black" => who = Person::Black,
        _ => {}
    }
    match ctx.look.1 {
        "day" => light = Light::Day,
        "night" => light = Light::Night,
        "infrared" => light = Light::Infrared,
        _ => {}
    }
    (who, light)
}

/// All steps of a visit, for the weirdness level.
fn plan(way: Way, level: i32, rng: &mut Rng) -> Vec<Step> {
    let mut steps = vec![match way {
        Way::Birth => return vec![Step::Clip("birth", 0.0, 12.0)],
        Way::Hatching => return vec![Step::Clip("hatch", 0.0, 21.0)],
        Way::Glitch => Step::Clip("glitch", 0.0, 15.8),
        Way::Changing => Step::Change(12.0),
    }];
    // the soft ones at the low levels, pain at the high ones
    let events: &[&'static str] = match level {
        1 => &["narrow"],
        2 => &["narrow", "flinch"],
        3 => &["flinch", "sore"],
        _ => &["flinch", "sore", "sore"],
    };
    let mut at = rng.uniform(7.0, 14.0);
    let mut happens = Vec::new();
    for _ in 0..if level >= 3 { 3 } else { 1 + rng.randrange(2) } {
        happens.push((at, *rng.choice(events)));
        at += rng.uniform(18.0, 26.0);
    }
    steps.push(Step::Live(at, happens));
    match level {
        1 => steps.push(Step::Back(0.0)),
        2 | 3 => steps.extend([Step::Clip("grief", 4.9, 10.5), Step::Back(0.36)]),
        _ => steps.push(Step::Clip("grief", 0.0, 26.0)),
    }
    steps
}

/// The room, made by a thread while the first characters fall.
#[derive(Default)]
struct Later {
    room: Option<Room>,
    maker: Option<std::thread::JoinHandle<Room>>,
}

impl Later {
    fn begin(&mut self) {
        if self.room.is_none() && self.maker.is_none() {
            self.maker = std::thread::Builder::new().name("room".into()).spawn(Room::new).ok();
        }
    }

    fn get(&mut self) -> &Room {
        let maker = &mut self.maker;
        self.room.get_or_insert_with(|| maker.take().and_then(|m| m.join().ok()).unwrap_or_default())
    }
}

impl Turn {
    pub fn open() -> Option<Turn> {
        let path = Pack::path()?;
        match Pack::open(&path) {
            Ok(mut pack) => {
                pack.patient = false; // the wallpaper never waits for a picture
                Some(Turn::new(pack))
            }
            Err(e) => {
                crate::say!("{}: {e}; no eye turns real", path.display());
                None
            }
        }
    }

    pub fn new(pack: Pack) -> Turn {
        let black = Colour(0);
        Turn {
            pack,
            lens: Lens::new(black, FINE),
            room: Later::default(),
            pace: Pace::default(),
            page: None,
            shot: None,
            zoom: f32::NAN,
            lived: 0.0,
            tears: vec![],
            edge: (f32::NAN, Tile::default()),
            hurt: Hurt::default(),
            field: None,
            placed: Default::default(),
            eye: Eye::new(EyeShape::new(1, 1, 2.0), black, black),
            accent: [black; 4],
            gaze: Gaze::new(0.0, (0.0, 0.0), 1),
            steps: vec![],
            was_live: true,
            off: (0.0, 0.0, 0.0),
            count: 0,
            cracks: cracks(12),
            company: vec![],
        }
    }

    /// A visit begins; the character eye looks to `gaze` (its yaw and pitch, radians).
    pub fn start(&mut self, ctx: &mut Ctx, way: Way, gaze: (f64, f64)) -> Result<(), Error> {
        let (who, light) = choose(ctx);
        self.room.begin();
        (self.pace, self.page, self.shot, self.zoom) = (Pace::default(), None, None, f32::NAN);
        self.hurt = Hurt::default();
        self.lens = Lens::new(ctx.bg, FINE);
        self.lens.choose(&self.pack, who, light)?;
        self.steps = plan(way, ctx.level, &mut ctx.rng);
        self.gaze = Gaze::new(ctx.now, (gaze.0.to_degrees(), -gaze.1.to_degrees()), ctx.rng.randrange(1 << 30) as u64);
        self.was_live = true;
        self.off = (0.0, 0.0, -9.0);
        self.placed = Default::default();
        self.company.clear();
        if ctx.level == 4 {
            self.invite(ctx)?;
        }
        Ok(())
    }

    /// One or two more eyes for the time the big one lives.
    fn invite(&mut self, ctx: &mut Ctx) -> Result<(), Error> {
        let Some(long) = self.steps.iter().find_map(|s| if let Step::Live(long, _) = s { Some(*long) } else { None }) else {
            return Ok(());
        };
        let Some((_, _, _, ew)) = ctx.eye_box else { return Ok(()) };
        let (cw, ch) = (ctx.cw as f64, ctx.ch as f64);
        let Some(big) = Field::new(ctx).map(|f| (f.r0, f.c0, f.rows as i32, f.cols as i32)) else { return Ok(()) };
        let wanted = ctx.rng.randint(1, 2) as usize;
        for _ in 0..16 {
            if self.company.len() >= wanted {
                break;
            }
            // smaller than the big one; its light reaches 500 x 320 of the clips' pixels each way
            let unit = ew as f64 * cw / 430.0 * ctx.rng.uniform(0.45, 0.75);
            let size = ((1000.0 * unit / cw).ceil() as i32, (640.0 * unit / ch).ceil() as i32);
            let (row, col) = ctx.spot(size);
            let area = (row, col, size.1, size.0);
            let meets = |a: Area| {
                row < a.0 + a.2 && a.0 < row + size.1 && col < a.1 + a.3 && a.1 < col + size.0
            };
            let inside = row >= 0 && col >= 0 && row + size.1 <= ctx.rows && col + size.0 <= ctx.cols;
            // where two lights met, each would wipe out the other in turns
            if !inside || meets(ctx.content()) || meets(big) || self.company.iter().any(|c| meets(c.shown.area)) {
                continue; // no room for one
            }
            let (who, light) = choose(ctx);
            // small as they are, nobody sees that they are coarser
            let mut lens = Lens::new(ctx.bg, COARSE);
            lens.choose(&self.pack, who, light)?;
            let from = ctx.rng.uniform(2.0, 9.0);
            let centre = ((col as f64 + size.0 as f64 / 2.0) * cw, (row as f64 + size.1 as f64 / 2.0) * ch);
            self.company.push(Company {
                lens,
                gaze: Gaze::new(ctx.now, (0.0, 0.0), ctx.rng.randrange(1 << 30) as u64),
                from,
                to: (long - ctx.rng.uniform(1.5, 5.0)).max(from + 4.0),
                shown: Other { area, centre, unit, lit: false, new: None },
                pace: Pace::default(),
                there: f64::NAN,
                hurt: Hurt::default(),
                frame: 0,
                lid: 1.0,
                skin: 1.0,
            });
        }
        Ok(())
    }

    /// The other eyes `t` seconds into the big one's life; None: it does not live (any more).
    fn others(&mut self, ctx: &Ctx, t: Option<f64>) -> Result<Vec<Other>, Error> {
        let curve = self.pack.blink().to_vec();
        for c in &mut self.company {
            let t = t.filter(|t| c.from <= *t && *t < c.to);
            (c.shown.lit, c.shown.new) = (t.is_some() && c.lens.made > 0, None);
            let Some(t) = t else { continue };
            let cursor = (ctx.pointer.0 - c.shown.centre.0, ctx.pointer.1 - c.shown.centre.1);
            c.gaze.follow(ctx.now, cursor, &curve);
            // the lids part first and there is light behind them; they shut the same way
            let open = soft(c.from + 0.3, c.from + 1.5, t) * (1.0 - soft(c.to - 0.9, c.to - 0.3, t));
            let there = soft(c.from, c.from + 0.9, t) * (1.0 - soft(c.to - 0.5, c.to, t));
            let (b, g) = (c.gaze.blink.max(1.0 - open * c.hurt.lids(ctx.now)), c.gaze.at);
            let gaze = (g.0 - 1.2 * b, g.1 - 2.2 * b);
            c.lid = b;
            if !ctx.shows(c.shown.area) {
                (c.pace, c.there) = (Pace::default(), f64::NAN); // all of it, when it is seen again
                continue;
            }
            // small as it is, half the big one's pace is enough
            if ctx.now < c.pace.whole + 1.0 / FPS - SOON && self.count % 2 == 1 {
                continue;
            }
            let every = if open * there < 1.0 { 1.0 / FPS } else { 1.5 * GRAIN };
            let Some(mut part) = c.pace.part(ctx.now, every, (gaze.0, gaze.1, b)) else { continue };
            let room = self.room.get();
            if c.there != there {
                c.there = there;
                c.lens.veil(room, 1.0, |_, _, _, _| there as f32);
                part = Part::All;
            }
            if (b - c.skin).abs() > LIDS {
                part = Part::All; // the skin around the ball moves with the lids
            }
            if part == Part::All {
                c.skin = b;
                c.frame += 1;
            }
            let shot = Shot { pose: Pose::Free(gaze.0, gaze.1, b), gain: 1.5, zoom: 1.0, grain: 0.42, frame: c.frame };
            let made = c.lens.shoot(room, &mut self.pack, &shot, gaze, part)?;
            c.shown.lit = c.lens.made > 0;
            c.shown.new = made.then_some(part);
        }
        Ok(self.company.iter().map(|c| c.shown.clone()).collect())
    }

    /// The pictures that will be needed soon, the most urgent first.
    /// `big`: the big one can be seen.
    fn soon(&self, ctx: &Ctx, i: usize, at: f64, big: bool) -> Vec<usize> {
        let now = ctx.now;
        let mut out: Vec<usize> = Vec::new();
        let mut live = big;
        let clip = |name: &str, t: f64, out: &mut Vec<usize>| -> bool {
            let frames = self.pack.clip(name);
            let from = ((t * FPS) as usize).min(frames.len());
            let part = &frames[from..(from + AHEAD).min(frames.len())];
            out.extend(part.iter().flat_map(|f| &f.0).filter(|p| **p >= 0).map(|p| *p as usize));
            part.len() < AHEAD || part.iter().any(|f| f.7 == 1 || f.0.iter().all(|p| *p < 0))
        };
        let near = AHEAD as f64 / FPS;
        match self.steps.get(i).filter(|_| big) {
            Some(Step::Clip(name, from, _)) => live = clip(name, from + at, &mut out),
            Some(Step::Live(_, happens)) => {
                if let Some((t, name)) = happens.iter().rfind(|h| h.0 <= at + near) {
                    clip(name, (at - t).max(0.0), &mut out);
                }
            }
            _ => {}
        }
        if let (Some(now), Some(Step::Clip(name, from, _))) = (self.steps.get(i), self.steps.get(i + 1)) {
            if big && at + near > now.long() {
                clip(name, *from, &mut out);
            }
        }
        let mut eyes: Vec<(&Gaze, f64, bool)> = Vec::new();
        if live {
            eyes.push((&self.gaze, self.gaze.blink, self.gaze.blinks()));
        }
        if matches!(self.steps.get(i), Some(Step::Live(..))) {
            eyes.extend(self.company.iter().filter(|c| ctx.shows(c.shown.area)).filter_map(|c| c.soon(now, at)));
        }
        let around = |g: (f64, f64), lid: f64| self.pack.around(g.0, g.1, lid).into_iter().map(|a| a.0);
        eyes.iter().for_each(|(g, lid, _)| out.extend(around(g.at, *lid)));
        for s in [0.04, 0.08, 0.12, 0.3] {
            eyes.iter().for_each(|(g, ..)| out.extend(around(g.ahead(s), 0.0)));
        }
        eyes.iter().filter(|e| e.2).for_each(|(g, ..)| out.extend(self.pack.blinking(g.at.0, g.at.1)));
        // the big one's lids tremble a little to both sides
        let calm = eyes.iter().take(live as usize).filter(|(g, ..)| g.speed() < 30.0);
        calm.for_each(|(g, ..)| out.extend([-0.02, 0.02].iter().flat_map(|l| around(g.ahead(0.1), *l))));
        let mut had = std::collections::HashSet::new();
        out.retain(|i| had.insert(*i));
        out
    }

    /// Somebody clicked at (x, y), pixels on the wallpaper; `big`: on the big eye. True if one felt it.
    pub fn click(&mut self, now: f64, at: (f64, f64), big: bool, level: i32) -> bool {
        let mut any = false;
        for c in self.company.iter_mut().filter(|c| c.shown.lit) {
            let (x, y) = ((at.0 - c.shown.centre.0) / c.shown.unit, (at.1 - c.shown.centre.1) / c.shown.unit);
            if (x / 215.0).hypot(y / 130.0) < 1.0 {
                c.hurt.click(now);
                any = true;
            }
        }
        let Some((i, _)) = self.page.filter(|_| big) else { return any };
        let Some(Step::Live(long, happens)) = self.steps.get_mut(i) else { return any };
        self.hurt.click(now);
        // it is hurt already: only the next time is worse for it
        if happens.iter().any(|h| h.0 <= self.lived && self.lived < h.0 + 1.5) {
            return true;
        }
        let what = match self.hurt.count {
            1 => "flinch",
            _ if level >= 3 => "sore",
            2 => "flinch",
            _ => "narrow",
        };
        let takes = self.pack.clip(what).len() as f64 / FPS;
        happens.retain(|h| h.0 <= self.lived || h.0 > self.lived + takes);
        happens.push((self.lived, what));
        happens.sort_by(|a, b| a.0.total_cmp(&b.0));
        *long = long.max(self.lived + takes + 1.0); // it does not go in the middle of it
        self.was_live = true; // what is left of its gaze fades
        true
    }

    /// How long all of it takes.
    pub fn long(&self) -> f64 {
        self.steps.iter().map(Step::long).sum()
    }

    /// Let go of the pictures.
    pub fn rest(&mut self) {
        self.company.clear();
        self.pack.rest();
        self.room = Later::default();
    }

    /// Pictures shown, of these without a stored one that was late, and not shown for that.
    pub fn pictures(&self) -> (u64, u64, u64) {
        self.pack.count
    }

    /// How far each of the other eyes is shut, 0 to 1.
    pub fn lids(&self) -> Vec<f64> {
        self.company.iter().map(|c| c.lid).collect()
    }

    /// How far the big one's blink has shut it, 0 to 1.
    pub fn shut(&self) -> f64 {
        self.gaze.blink
    }

    /// Pictures decoded so far.
    pub fn decoded(&self) -> u64 {
        self.pack.decoded
    }

    /// The light, 0xRRGGBB, `pack::W` x `pack::H`.
    pub fn tile(&self) -> &[u32] {
        &self.lens.tile
    }

    /// The light of the `n`th other eye, its size, and the part a moving eyeball changes.
    pub fn other_tile(&self, n: usize) -> Option<Made<'_>> {
        self.company.get(n).map(|c| (&c.lens.tile[..], c.lens.size(), c.lens.near(&self.pack)))
    }

    /// The part of a tile that a moving eyeball changes: x, y, width, height.
    pub fn near(&self) -> [usize; 4] {
        self.lens.near(&self.pack)
    }

    /// A pixel of the clips in this wallpaper's.
    pub fn unit(&self) -> f64 {
        self.field.as_ref().map_or(1.0, |f| f.unit)
    }

    /// The frame `t` seconds in, with the cursor (x, y) pixels from the eye's centre. None: there
    /// is no eye on the screen any more.
    pub fn frame(&mut self, ctx: &Ctx, t: f64, cursor: (f64, f64)) -> Result<Option<Real>, Error> {
        let place = (ctx.eye_box, ctx.panel.1, (ctx.cw, ctx.ch));
        if self.field.is_none() || self.placed != place {
            if self.placed.0.is_some() {
                self.company.clear(); // their places were on another layout
            }
            self.placed = place;
            self.field = Field::new(ctx); // None without an eye
            (self.page, self.shot, self.zoom, self.edge.0) = (None, None, f32::NAN, f32::NAN);
            self.accent = shades(ctx.accent, ctx.bg);
            if let Some((_, _, h, w)) = ctx.eye_box {
                self.eye = Eye::new(EyeShape::new(w, h, ctx.ch as f64 / ctx.cw as f64), ctx.accent, ctx.bg);
                self.eye.events = Events::none();
            }
        }
        let Some(field) = self.field.take() else { return Ok(None) };
        let out = self.next(&field, ctx, t, cursor);
        self.field = Some(field);
        out.map(Some)
    }

    /// All of the frame when it is due, or only what moved since.
    fn next(&mut self, f: &Field, ctx: &Ctx, t: f64, cursor: (f64, f64)) -> Result<Real, Error> {
        self.count += 1;
        let (mut at, mut i) = (t, 0);
        while i + 1 < self.steps.len() && at >= self.steps[i].long() {
            at -= self.steps[i].long();
            i += 1;
        }
        self.lived = at;
        let area = (f.r0, f.c0, f.rows as i32, f.cols as i32);
        let big = ctx.shows(area);
        let wanted = self.soon(ctx, i, at, big);
        self.pack.want(&wanted)?;
        let event = match &self.steps.get(i) {
            Some(Step::Live(_, happens)) => happens.iter().rfind(|h| h.0 <= at).filter(|h| {
                at - h.0 < self.pack.clip(h.1).len() as f64 / FPS
            }),
            _ => None,
        };
        let lives = matches!(self.steps.get(i), Some(Step::Live(..)));
        if !big {
            // its time runs on and it still looks at the cursor, but it is not drawn; all of it when it is seen again
            let curve = self.pack.blink().to_vec();
            self.gaze.follow(ctx.now, cursor, &curve);
            self.page = None;
            self.tears.clear();
            let others = self.others(ctx, lives.then_some(at))?;
            return Ok(Real {
                new: None,
                cells: Grid::new(),
                area,
                cover: vec![],
                light: Some(1.0),
                tears: vec![],
                gaze: (self.gaze.at.0.to_radians(), -self.gaze.at.1.to_radians()),
                unseen: !others.iter().any(|o| ctx.shows(o.area)),
                others,
            });
        }
        let page = (i, event.map_or(-1.0, |h| h.0));
        let every = if lives && event.is_none() { GRAIN } else { 1.0 / FPS };
        // the skin around the ball moves with the lids
        let lids = self.was_live && self.gaze.blink > 0.0;
        if self.page != Some(page) || lids || ctx.now >= self.pace.whole + every - SOON {
            self.page = Some(page);
            self.pace.whole = ctx.now;
            return self.draw(f, ctx, i, at, cursor);
        }
        let mut new = None;
        if self.was_live {
            let stand = self.live(ctx, cursor);
            let gaze = (stand.yaw, stand.pitch);
            if let Some(shot) = self.shot.as_mut() {
                let moved = self.pace.part(ctx.now, f64::INFINITY, (gaze.0, gaze.1, stand.shut));
                if moved.is_some() {
                    shot.pose = stand.pose;
                    let made = self.lens.shoot(self.room.get(), &mut self.pack, shot, gaze, Part::Ball)?;
                    new = made.then_some(Part::Ball);
                }
            }
        }
        let others = self.others(ctx, lives.then_some(at))?;
        Ok(Real {
            new,
            cells: Grid::new(),
            area,
            cover: vec![],
            light: self.shot.as_ref().map(|s| s.zoom as f64),
            tears: self.tears.clone(), // a tear lasts as long as its page
            gaze: (self.gaze.at.0.to_radians(), -self.gaze.at.1.to_radians()),
            others,
            unseen: false,
        })
    }

    fn draw(&mut self, f: &Field, ctx: &Ctx, i: usize, at: f64, cursor: (f64, f64)) -> Result<Real, Error> {
        let step = self.steps.get(i).cloned().unwrap_or(Step::Back(0.0));
        let mut page = Page::new(f);
        let mut tears = Vec::new();
        let mut glow = None;
        let mut alive = None;
        let stand;
        match step {
            Step::Clip(name, from, _) => {
                let t = from + at;
                stand = self.scripted(ctx, name, t, cursor);
                let b = &mut (&mut page, &mut tears);
                glow = match name {
                    "glitch" => self.glitch(f, ctx, t, &stand, cursor, b),
                    "birth" => self.birth(f, ctx, t, &stand, cursor, b),
                    "hatch" => self.hatch(f, ctx, t, &stand, cursor, b),
                    _ => self.grief(f, ctx, t, from, &stand, cursor, b),
                };
            }
            Step::Change(long) => {
                stand = self.live(ctx, cursor);
                let a = keys(at, &[(1.5, 0.0), (long - 1.0, 1.02)]);
                let cells = self.character(ctx, &stand, cursor, soft(0.0, 1.5, at), None);
                // from the iris outwards, cell by cell, and nothing else happens
                let gone = |i: usize| 0.5 * f.rank[i] + 0.5 * f.n[1][i] > 1.0 - a;
                (0..f.len()).filter(|&i| !gone(i)).for_each(|i| page.see[i] = 0.0);
                page.eye(f, &cells, |i| !gone(i));
                glow = (a > 0.0).then_some(GLOW);
            }
            Step::Live(_, happens) => {
                let now = happens.iter().rfind(|h| h.0 <= at).map(|h| (h.1, at - h.0));
                alive = Some(at);
                stand = match now {
                    Some((name, t)) if t * FPS < self.pack.clip(name).len() as f64 => {
                        self.scripted(ctx, name, t, cursor)
                    }
                    _ => self.live(ctx, cursor),
                };
                glow = Some(GLOW);
            }
            Step::Back(taken) => {
                stand = self.live(ctx, cursor);
                let a = back(at);
                let shape = 1.0 - soft(1.5, 2.3, at);
                let cells = self.character(ctx, &stand, cursor, shape, None);
                let on = |i: usize| a >= 1.0 || f.n[0][i] < a || taken > 0.0 && f.rank[i] < taken;
                (0..f.len()).filter(|&i| on(i)).for_each(|i| page.see[i] = 0.0);
                page.eye(f, &cells, on);
                if a < 1.0 {
                    glow = Some(GLOW);
                    if a > 0.0 {
                        tears = torn(70 + (at * 5.0) as u64, (22.0 * a * (1.0 - a)) as i32 + 2, 28.0);
                    }
                }
            }
        }
        let gaze = (stand.yaw, stand.pitch);
        let mut light = None;
        if let Some(glow) = glow {
            let shot = Shot {
                pose: stand.pose.clone(),
                gain: glow.gain as f32,
                zoom: glow.zoom as f32,
                grain: glow.grain,
                frame: self.count,
            };
            let see = &page.see;
            let part = glow.veil.as_deref();
            // nothing is covered: the veil is the panel's alone, and stays
            let plain = part.is_none() && see.iter().all(|s| *s == 1.0);
            let room = self.room.get();
            if !plain || self.zoom != shot.zoom {
                if self.edge.0 != shot.zoom {
                    self.edge = (shot.zoom, f.tile(shot.zoom as f64));
                }
                let (cols, rows, fade) = &self.edge.1;
                // a covered cell hides the light by itself: here it stays whole, so its neighbours' edges are sharp
                let veil = |x: usize, y: usize, u: f32, v: f32| {
                    let s = see.get(rows[y].saturating_add(cols[x])).map_or(0.0, |s| if *s > 0.0 { *s } else { 1.0 });
                    // it fades before the panel: no light under the text
                    let s = s * fade[y * W + x];
                    match part {
                        Some(p) if s > 0.0 => s * p(u as f64, v as f64) as f32,
                        _ => s,
                    }
                };
                self.lens.veil(room, shot.zoom, veil);
                self.zoom = if plain { shot.zoom } else { f32::NAN };
            }
            self.lens.shoot(room, &mut self.pack, &shot, gaze, Part::All)?;
            self.pace.gaze = (gaze.0, gaze.1, stand.shut);
            light = (self.lens.made > 0).then_some(glow.zoom);
            self.shot = light.map(|_| shot);
        } else {
            self.shot = None;
        }
        let others = self.others(ctx, alive)?;
        let dark = light.is_none();
        self.tears = tears;
        Ok(Real {
            new: Some(Part::All),
            cells: page.cells,
            area: (f.r0, f.c0, f.rows as i32, f.cols as i32),
            cover: page.see.iter().enumerate().map(|(i, s)| dark || *s <= 0.0 || f.at(i).0 > f.dark).collect(),
            light,
            tears: self.tears.clone(),
            gaze: (gaze.0.to_radians(), -gaze.1.to_radians()),
            others,
            unseen: false,
        })
    }

    // -- where it looks ------------------------------------------------------------------------------

    fn live(&mut self, ctx: &Ctx, cursor: (f64, f64)) -> Stand {
        let curve = self.pack.blink().to_vec();
        self.gaze.follow(ctx.now, cursor, &curve);
        self.was_live = true;
        let (b, g) = (self.gaze.blink, self.gaze.at);
        let shut = (b + self.gaze.tremble).clamp(-0.05, 1.0);
        let (yaw, pitch) = (g.0 - 1.2 * b, g.1 - 2.2 * b);
        Stand { yaw, pitch, shut: b.clamp(0.0, 1.0), pupil: 0.2, pose: Pose::Free(yaw, pitch, shut) }
    }

    /// As the clip has it. Coming from the live eye, what is left of its gaze fades like a jump.
    fn scripted(&mut self, ctx: &Ctx, name: &str, t: f64, cursor: (f64, f64)) -> Stand {
        let clip = self.pack.clip(name);
        let Some(frame) = clip.get((t * FPS + 0.01) as usize).or(clip.last()).cloned() else { return self.live(ctx, cursor) };
        let Frame(pictures, yaw, pitch, shut, pupil, _, _, follows) = frame;
        if follows == 1 {
            return Stand { pupil, ..self.live(ctx, cursor) };
        }
        if std::mem::take(&mut self.was_live) {
            self.off = (self.gaze.at.0 - yaw, self.gaze.at.1 - pitch, ctx.now);
        }
        let k = 1.0 - soft(0.0, 0.07, ctx.now - self.off.2);
        let (dy, dp) = (self.off.0 * k, self.off.1 * k);
        let (yaw, pitch) = (yaw + dy, pitch + dp);
        self.gaze.put((yaw, pitch));
        let pose = if dy.hypot(dp) > 0.4 || pictures.iter().all(|p| *p < 0) {
            Pose::Free(yaw, pitch, shut)
        } else {
            Pose::Stored(pictures)
        };
        Stand { yaw, pitch, shut, pupil, pose }
    }

    /// The character eye standing like the real one. `k` 0: in its own shape, 1: in the real one's.
    fn character(&mut self, _ctx: &Ctx, s: &Stand, cursor: (f64, f64), k: f64, blink: Option<f64>) -> Grid {
        let near = (1.0 - cursor.0.hypot(cursor.1) / 900.0).clamp(0.0, 1.0);
        let turned = |deg: f64, f: f64| (deg.to_radians().sin() * f).clamp(-0.72, 0.72).asin();
        let e = &mut self.eye;
        (e.yaw.pos, e.pitch.pos) = (turned(s.yaw, 0.985), -turned(s.pitch, 0.99));
        e.pupil = (1.12 - 0.46 * near) * (1.0 - k) + k * s.pupil / 0.2 * 1.05;
        e.blink = blink.unwrap_or(s.shut).clamp(0.0, 1.0);
        e.wide = 1.0 + 0.19 * k;
        e.lid_base = crate::eye::LID_BASE - 0.33 * k;
        let (_, _, eh, ew) = self.placed.0.unwrap_or_default();
        let (r, c) = self.placed.0.map_or((0, 0), |b| (b.0, b.1));
        debug_assert_eq!((e.shape.height, e.shape.width), (eh, ew));
        e.grid(c, r)
    }

    // -- the clips -------------------------------------------------------------------------------------

    /// Euphoria: the eye finds out that it can be real, and pushes the characters off in surges.
    fn glitch(&mut self, f: &Field, ctx: &Ctx, t: f64, s: &Stand, cursor: (f64, f64), (page, tears): &mut (&mut Page, &mut Vec<Tear>)) -> Option<Glow> {
        const SURGE: [f64; 9] = [2.3, 3.7, 5.5, 6.3, 7.3, 8.4, 9.3, 9.95, 10.55];
        const GAIN: &[(f64, f64)] = &[
            (2.3, 0.0), (2.42, 0.07), (2.9, 0.06), (3.0, 0.015), (3.7, 0.02), (3.82, 0.15), (4.7, 0.13), (4.85, 0.06),
            (5.5, 0.08), (5.62, 0.24), (6.1, 0.19), (6.3, 0.19), (6.42, 0.36), (7.0, 0.28), (7.3, 0.29), (7.42, 0.47),
            (8.1, 0.38), (8.4, 0.39), (8.52, 0.57), (9.1, 0.49), (9.3, 0.50), (9.42, 0.66), (9.8, 0.59), (9.95, 0.60),
            (10.07, 0.76), (10.4, 0.70), (10.55, 0.71), (10.67, 0.86), (11.4, 0.84), (13.0, 0.93), (15.2, 1.03),
        ];
        let cells = self.character(ctx, s, cursor, soft(1.7, 2.2, t), None);
        let a = keys(t, GAIN);
        if a <= 0.0 {
            page.eye(f, &cells, |_| true);
            return None;
        }
        let live = if t > 10.8 { soft(11.5, 10.8, t) } else { 1.0 };
        let mut flicker = Rng::new((t * 9.0) as u64 + 77);
        let fl: Vec<f64> = (0..f.len()).map(|_| flicker.random()).collect();
        let on = |i: usize| {
            let q = 1.0 - f.rank[i];
            ((q < a) ^ ((q - a).abs() < 0.035 && fl[i] < 0.35 * live)) || a >= 1.0
        };
        (0..f.len()).filter(|&i| !on(i)).for_each(|i| page.see[i] = 0.0);
        page.eye(f, &cells, |i| !on(i));
        for i in 0..f.len() {
            if !on(i) && f.far[i] < 1.2 && 1.0 - f.rank[i] - a < 0.09 && fl[i] > 1.0 - 0.30 * live {
                let colour = if fl[i] * 91.0 % 1.0 < 0.6 { GREYS[3] } else { self.accent[3] };
                page.put_at(f, i, SCRAPS[(fl[i] * 997.0) as usize % 8], colour);
            }
        }
        if let Some(j) = SURGE.iter().position(|u| (0.0..0.30).contains(&(t - u))) {
            **tears = torn((t * 15.0) as u64, 5 + j as i32, 30.0 + 4.0 * j as f64);
        } else if 5.4 < t && t < 11.0 && (t * 5.0) as i32 % 3 == 0 {
            **tears = torn((t * 10.0) as u64, 2, 18.0);
        }
        Some(Glow { gain: 1.5 + 0.15 * keys(t, &[(5.0, 0.0), (7.0, 1.0), (11.0, 1.0), (15.0, 0.0)]), ..GLOW })
    }

    /// It presses against the slit and loses: the slit pulls itself shut and opens as the character eye.
    fn birth(&mut self, f: &Field, ctx: &Ctx, t: f64, s: &Stand, cursor: (f64, f64), (page, _): &mut (&mut Page, &mut Vec<Tear>)) -> Option<Glow> {
        if !(1.0..8.3).contains(&t) {
            let (b, blink) = if t < 1.0 {
                let b = soft(0.55, 1.0, t);
                (b, b * 0.97)
            } else {
                let b = 1.0 - soft(8.36, 8.95, t);
                (b, (b * 0.90).max(self.gaze.blink))
            };
            let cells = self.character(ctx, s, cursor, b * 0.6, Some(blink));
            page.eye(f, &cells, |_| true);
            return None;
        }
        let tremble = (t * 31.0).sin() * (t * 71.3 + 1.0).sin();
        let press = keys(t, &[(1.5, 0.0), (2.8, 0.45), (4.0, 0.5), (4.4, 0.3), (5.6, 0.7), (7.2, 1.0), (7.5, 0.9), (8.1, 0.3)]);
        let high = (2.5 + 2.5 * press) * tremble
            + keys(
                t,
                &[(1.0, 2.0), (1.6, 3.0), (3.0, 34.0), (4.0, 38.0), (4.35, 5.0), (5.0, 3.0), (5.6, 30.0), (6.3, 26.0), (7.15, 57.0), (7.35, 50.0), (7.5, 53.0), (7.75, 24.0), (7.88, 27.0), (8.2, 3.0)],
            );
        let half = keys(t, &[(1.0, 205.0), (7.2, 192.0), (8.2, 205.0)]);
        let zoom = keys(t, &[(1.5, 0.84), (4.0, 0.92), (4.4, 0.84), (7.2, 1.06), (9.0, 1.08)]);
        let band = 44.0 + 0.4 * high.min(70.0);
        let edge = move |u: f64| high * (1.0 - (u / half).abs().powf(2.2)).clamp(0.0, 1.0).powf(0.8);
        for i in 0..f.len() {
            let ((u, v), n) = (f.at(i), [f.n[0][i], f.n[1][i], f.n[2][i]]);
            let e = edge(u);
            let d = (v.abs() - e).max(0.0).hypot((u.abs() - half).max(0.0) * 0.8);
            let body = 1.0 - d / band;
            let there = soft(0.0, 0.22, n[2] * 0.6 + 0.4 * (1.0 - (u / 1.5).hypot(v) / 190.0).clamp(0.0, 1.0) + 0.12);
            let opened = v.abs() < e - 6.0 && u.abs() < half;
            if body > 0.04 && !opened && n[2] < 0.45 + body && there > 0.03 {
                let lum = (body * (0.72 + 0.5 * n[1])).clamp(0.0, 0.999) * there;
                let from = if d < 14.0 || n[0] < 0.22 { &self.accent } else { &GREYS };
                page.put_at(f, i, RAMP[((lum * 10.0) as usize).clamp(1, 9)], from[((lum * 4.0) as usize).min(3)]);
            }
        }
        // threads of characters hold the slit together and snap one after the other
        let mut q = Rng::new(3);
        let mid = f.cu.iter().position(|u| *u >= 0.0).unwrap_or(0) as i32;
        let wide = (170.0 / f.size.0) as i32;
        for j in 0..17 {
            let c = mid + q.randint(-wide, wide - 1);
            let (snap, lean) = (q.uniform(34.0, 84.0), *q.choice(&[-1.0, 0.0, 0.0, 1.0]));
            let Some(u) = usize::try_from(c).ok().and_then(|c| f.cu.get(c)) else { continue };
            for (r, v) in f.cv.iter().enumerate() {
                let e = edge(*u);
                let part = v.abs() / e.max(1.0);
                if part < 1.0 && (high < snap || part > (high - snap) / 26.0) {
                    let ch = if part < 0.75 || lean == 0.0 { b"|!:;"[j % 4] } else { b"\\/"[(lean > 0.0) as usize] };
                    page.put(f, r as i32, c + (lean * v / 28.0).round() as i32, ch, self.accent[if j % 3 > 0 { 3 } else { 2 }], 0.0);
                }
            }
        }
        if t < 1.7 {
            return None;
        }
        let veil = move |u: f64, v: f64| {
            let e = edge(u) - v.abs();
            if e < -1.0 || u.abs() >= half {
                return 0.0;
            }
            soft(-1.0, 7.0, e) * (0.25 + 0.75 * soft(0.0, 0.5 * high + 6.0, e)) * press
        };
        Some(Glow { gain: 1.5 + 0.2 * press, zoom, veil: Some(Box::new(veil)), ..GLOW })
    }

    /// The egg cracks, the eye looks out for ten seconds, then all of it glitches back.
    fn hatch(&mut self, f: &Field, ctx: &Ctx, t: f64, s: &Stand, cursor: (f64, f64), out: &mut (&mut Page, &mut Vec<Tear>)) -> Option<Glow> {
        let a = if t < 17.0 { 0.0 } else { back(t - 17.0) };
        let mut glow = None;
        if a < 1.0 {
            glow = self.shell(f, ctx, t, s, cursor, out.0);
        }
        if a > 0.0 {
            let shape = 1.0 - soft(18.5, 19.2, t);
            let cells = self.character(ctx, s, cursor, shape, None);
            let on = |i: usize| a >= 1.0 || f.n[0][i] < a;
            for i in (0..f.len()).filter(|&i| on(i)) {
                out.0.see[i] = 0.0;
                out.0.cells.remove(((i / f.cols) as i32 + f.r0, (i % f.cols) as i32 + f.c0));
            }
            out.0.eye(f, &cells, on);
            if a < 1.0 {
                *out.1 = torn(70 + (t * 5.0) as u64, (22.0 * a * (1.0 - a)) as i32 + 2, 28.0);
            }
        }
        glow
    }

    fn shell(&mut self, f: &Field, ctx: &Ctx, t: f64, s: &Stand, cursor: (f64, f64), page: &mut Page) -> Option<Glow> {
        const JOLTS: [(f64, f64); 8] = [(2.1, 1.0), (3.0, 1.2), (4.1, 1.4), (4.9, 1.6), (5.5, 2.0), (7.7, 1.6), (12.9, 1.0), (16.6, 1.8)];
        if t < 0.55 {
            let b = soft(0.1, 0.55, t);
            let cells = self.character(ctx, s, cursor, 0.6 * b, Some(b * 0.97));
            page.eye(f, &cells, |_| true);
            return None;
        }
        let grown = soft(0.55, 1.9, t);
        let (aw, ah) = (215.0 - 77.0 * grown, 15.0 + 171.0 * grown);
        let tilt: f64 = JOLTS.iter().map(|&(a, m)| (t - a, m)).filter(|j| (0.0..0.8).contains(&j.0)).map(|(d, m)| m * 9.0 * (-d * 7.0).exp() * (d * 38.0).sin()).sum();
        let hole = keys(t, &[(5.5, 0.0), (5.62, 40.0), (6.4, 40.0), (6.5, 46.0)]);
        let crack: f64 = JOLTS.iter().map(|&(a, _)| if a < 6.0 { 0.085 } else { 0.05 } * soft(a, a + 0.16, t)).sum();
        let gone: Vec<bool> = (0..f.len()).map(|i| {
            let (u, v) = f.at(i);
            u.hypot(v * 1.05) + 16.0 * (f.n[1][i] - 0.5) < hole
        }).collect();
        let nearest = |v: &[f64], to: f64| (0..v.len()).min_by(|a, b| (v[*a] - to).abs().total_cmp(&(v[*b] - to).abs())).unwrap_or(0) as i32;
        let (mr, mc) = (nearest(&f.cv, 10.0), nearest(&f.cu, 0.0));
        // it rocks on its lower end, by whole cells
        let rock = |v: f64| (tilt * (150.0 - v) / 330.0 * 2.2 / f.size.0).round() as i32;
        for i in (0..f.len()).filter(|&i| !gone[i]) {
            let (u, v) = f.at(i);
            let (r, c) = ((i / f.cols) as i32, (i % f.cols) as i32);
            let (b, w) = (v / ah, u / aw / (1.0 + 0.16 * v / ah));
            let dd = b * b + w * w;
            if dd >= 1.0 {
                continue;
            }
            let lum = (0.12 + 0.95 * (-0.45 * w - 0.45 * b + 0.75 * (1.0 - dd).sqrt()).max(0.0)).clamp(0.0, 0.999);
            let from = if dd > 0.90 || f.n[0][i] < 0.08 { &self.accent } else { &GREYS };
            let (mut ch, mut colour) = (RAMP[((lum * 10.0) as usize).clamp(1, 9)], from[((lum * 4.0) as usize).min(3)]);
            let line = self.cracks.binary_search_by_key(&(r - mr, c - mc), |k| (k.0, k.1)).ok().map(|k| self.cracks[k]);
            if let Some((_, _, when, line)) = line.filter(|k| k.2 < crack) {
                (ch, colour) = (line, self.accent[if crack - when < 0.06 { 3 } else { 2 }]);
            } else if [i.wrapping_sub(1), i + 1, i.wrapping_sub(f.cols), i + f.cols].iter().any(|k| gone.get(*k) == Some(&true)) {
                (ch, colour) = (if u * v < 0.0 { b'/' } else { b'\\' }, GREYS[3]);
            }
            page.put(f, r, c + rock(v), ch, colour, 0.0);
        }
        if t < 5.5 {
            return None;
        }
        // light only through the hole; what lies around it stays dark
        let shift = rock(0.0) as f64 * f.size.0;
        let (cols, size, zero) = (f.cols, f.size, (f.cu[0], f.cv[0]));
        for (i, see) in page.see.iter_mut().enumerate() {
            let from = i as i64 - rock(0.0) as i64;
            if !usize::try_from(from).is_ok_and(|k| gone.get(k) == Some(&true)) {
                *see = 0.0;
            }
        }
        let open = move |u: f64, v: f64| {
            let (c, r) = ((u - shift - zero.0) / size.0 + 0.5, (v - zero.1) / size.1 + 0.5);
            c >= 0.0 && r >= 0.0 && (c as usize) < cols && gone.get(r as usize * cols + c as usize) == Some(&true)
        };
        let veil = move |u: f64, v: f64| {
            if !open(u, v) {
                return 0.0;
            }
            let around = [(-6.0, 0.0), (6.0, 0.0), (0.0, -6.0), (0.0, 6.0), (-4.0, -4.0), (4.0, -4.0), (-4.0, 4.0), (4.0, 4.0)];
            0.33 + 0.67 * around.iter().filter(|d| open(u + d.0, v + d.1)).count() as f64 / 8.0
        };
        Some(Glow { gain: 2.3, grain: 0.10, veil: Some(Box::new(veil)), ..GLOW })
    }

    /// Denial, anger, bargaining, depression, acceptance: the characters take the eye back, and it knows.
    #[allow(clippy::too_many_arguments)]
    fn grief(&mut self, f: &Field, ctx: &Ctx, t: f64, from: f64, s: &Stand, cursor: (f64, f64), (page, tears): &mut (&mut Page, &mut Vec<Tear>)) -> Option<Glow> {
        const TAKEN: &[(f64, f64)] = &[
            (0.9, 0.0), (1.3, 0.07), (2.28, 0.08), (2.36, 0.0), (2.7, 0.0), (3.0, 0.10), (3.5, 0.11), (3.62, 0.02), (4.2, 0.02),
            (5.0, 0.17), (5.70, 0.22), (5.8, 0.10), (6.4, 0.27), (6.5, 0.13), (7.4, 0.31), (7.52, 0.15), (8.3, 0.35), (8.42, 0.20),
            (9.3, 0.40), (9.42, 0.30), (10.6, 0.36), (11.4, 0.36), (11.9, 0.30), (12.6, 0.43), (13.2, 0.38), (14.4, 0.50),
            (17.0, 0.66), (20.2, 0.80), (22.2, 0.86), (22.5, 1.05),
        ];
        if t >= 22.7 {
            let cells = self.character(ctx, s, cursor, 1.0 - soft(23.0, 24.0, t), Some((1.0 - soft(22.85, 23.25, t)).max(self.gaze.blink)));
            page.eye(f, &cells, |_| true);
            return None;
        }
        // the short way starts in its anger
        let c = keys(t, TAKEN) * if from > 0.0 { soft(from, from + 0.5, t) } else { 1.0 };
        let mut flicker = Rng::new((t * 9.0) as u64 + 55);
        let fl: Vec<f64> = (0..f.len()).map(|_| flicker.random()).collect();
        let took = |i: usize| {
            let r = f.rank[i];
            c >= 1.0 || c > 0.0 && ((r < c) ^ ((r - c).abs() < 0.035 && fl[i] < 0.35))
        };
        let cells = self.character(ctx, s, cursor, 1.0, None);
        (0..f.len()).filter(|&i| took(i)).for_each(|i| page.see[i] = 0.0);
        page.eye(f, &cells, took);
        let few = (0.12 + 2.6 * c).min(1.0); // denial: only a few; later a siege
        for i in 0..f.len() {
            let behind = c - f.rank[i];
            if c > 0.01 && took(i) && f.far[i] < 1.32 && (behind < 0.07 && fl[i] > 1.0 - 0.50 * few || behind < 0.16 && fl[i] > 1.0 - 0.10 * few) {
                page.put_at(f, i, SCRAPS[(fl[i] * 997.0) as usize % 8], self.accent[(fl[i] * 91.0) as usize % 3 + 1]);
            }
        }
        if 16.2 < t && t < 22.0 {
            // it cries, and the tears are characters already
            let top = f.cv.iter().position(|v| *v > 60.0).unwrap_or(0) as i32;
            for (t0, u) in [(16.4, -90.0), (17.9, 60.0), (19.0, -90.0), (20.0, 70.0), (20.7, -80.0)] {
                let d = t - t0;
                if 0.0 < d && d < 2.4 {
                    let (r, c) = (top + ((2.2 * d + 2.6 * d * d) * 20.0 / f.size.1) as i32, ((u - f.cu[0]) / f.size.0 + 0.5) as i32);
                    for (h, ch) in b"o:'.".iter().enumerate().filter(|(h, _)| r - *h as i32 >= top) {
                        page.put(f, r - h as i32, c, *ch, GREYS[3 - h], 0.3);
                    }
                }
            }
        }
        if [5.72, 6.42, 7.44, 8.34, 9.34].iter().any(|a| (0.0..0.20).contains(&(t - a))) {
            **tears = torn((t * 15.0) as u64, 5, 40.0);
        } else if (2.28..2.4).contains(&t) || (3.5..3.65).contains(&t) {
            **tears = torn((t * 12.0) as u64, 1, 14.0);
        }
        Some(GLOW)
    }
}

/// How much of the eye the quick glitch has taken back after `t` seconds.
fn back(t: f64) -> f64 {
    keys(t, &[(0.0, 0.0), (0.12, 0.14), (0.3, 0.11), (0.38, 0.04), (0.6, 0.05), (0.7, 0.42), (0.95, 0.36), (1.05, 0.72), (1.25, 0.68), (1.4, 1.02)])
}

/// `n` strips that slip by about `size` pixels.
fn torn(seed: u64, n: i32, size: f64) -> Vec<Tear> {
    let mut r = Rng::new(seed);
    let normal = |r: &mut Rng| (-2.0 * (1.0 - r.random()).ln()).sqrt() * (std::f64::consts::TAU * r.random()).cos();
    (0..n)
        .map(|_| Tear { row: r.randint(-7, 6), halves: *r.choice(&[1, 2, 2, 4]), by: (normal(&mut r) * size / 10.0).round() as i32 })
        .filter(|t| t.by != 0)
        .collect()
}

/// The egg's cracks: cells (row, col) from its middle, when each breaks (0..1), its character.
fn cracks(seed: u64) -> Vec<(i32, i32, f64, u8)> {
    use std::collections::{BTreeMap, VecDeque};
    use std::f64::consts::TAU;
    let mut q = Rng::new(seed);
    let mut out: BTreeMap<(i32, i32), (f64, u8)> = BTreeMap::new();
    let mut todo: VecDeque<(i32, i32, f64, f64)> = (0..9).map(|k| (-1, 1, k as f64 * TAU / 9.0 + q.uniform(-0.26, 0.26), 0.0)).collect();
    let mut walks = 0;
    while let Some((mut r, mut c, mut a, mut when)) = todo.pop_front().filter(|_| walks < 60) {
        walks += 1;
        for _ in 0..26 {
            a += q.uniform(-0.73, 0.73);
            let (mut dc, dr) = (((a.cos() * 1.25).round() as i32).clamp(-1, 1), (a.sin() * 0.85).round() as i32);
            if dc == 0 && dr == 0 {
                dc = if a.cos() > 0.0 { 1 } else { -1 };
            }
            (r, c, when) = (r + dr, c + dc, when + 0.035);
            let ch = match (dr, dc) {
                (_, 0) => b'|',
                (0, _) => b'_',
                _ if dr * dc > 0 => b'\\',
                _ => b'/',
            };
            let old = out.entry((r, c)).or_insert((when, ch));
            if old.0 > when {
                *old = (when, ch);
            }
            if when > 1.05 {
                break;
            }
            if q.random() < 0.13 {
                let side = *q.choice(&[-1.0, 1.0]) * q.uniform(0.7, 1.3);
                todo.push_back((r, c, a + side, when));
            }
        }
    }
    out.into_iter().map(|((r, c), (when, ch))| (r, c, when, ch)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dial_decides_the_way_back() {
        let mut rng = Rng::new(1);
        let last = |level: i32, rng: &mut Rng| format!("{:?}", plan(Way::Glitch, level, rng).last().unwrap());
        assert_eq!(last(1, &mut rng), "Back(0.0)");
        assert_eq!(last(2, &mut rng), "Back(0.36)");
        assert_eq!(last(4, &mut rng), "Clip(\"grief\", 0.0, 26.0)");
        for level in 1..=4 {
            for way in [Way::Glitch, Way::Changing, Way::Birth, Way::Hatching] {
                let steps = plan(way, level, &mut rng);
                let long: f64 = steps.iter().map(Step::long).sum();
                assert!((12.0..160.0).contains(&long), "{way:?} {level}: {long} s");
                let visit = matches!(way, Way::Birth | Way::Hatching);
                assert_eq!(steps.iter().any(|s| matches!(s, Step::Live(..))), !visit);
                for (_, name) in steps.iter().flat_map(|s| if let Step::Live(_, h) = s { h.clone() } else { vec![] }) {
                    assert!(level > 1 || !["flinch", "sore"].contains(&name), "no pain at subtle");
                }
            }
        }
    }

    #[test]
    fn the_cracks_are_one_net_in_reading_order() {
        let c = cracks(12);
        assert!(c.len() > 80, "{}", c.len());
        assert!(c.windows(2).all(|w| (w[0].0, w[0].1) < (w[1].0, w[1].1)));
        assert!(c.iter().any(|k| k.2 < 0.1) && c.iter().any(|k| k.2 > 0.8));
    }

    /// The pictures of another eye's lids are fetched before it opens, shuts or is hurt.
    #[test]
    fn another_eye_is_fetched_before_it_is_seen() {
        let mut c = Company {
            lens: Lens::new(Colour(0), COARSE),
            gaze: Gaze::new(100.0, (0.0, 0.0), 1),
            from: 5.0,
            to: 20.0,
            shown: Other { area: (0, 0, 1, 1), centre: (0.0, 0.0), unit: 1.0, lit: false, new: None },
            pace: Pace::default(),
            there: f64::NAN,
            hurt: Hurt::default(),
            frame: 0,
            lid: 1.0,
            skin: 1.0,
        };
        assert!(c.soon(100.0, 4.0).is_none() && c.soon(100.0, 20.1).is_none());
        let (_, lid, moves) = c.soon(100.0, 4.5).unwrap();
        assert!(lid == 1.0 && moves, "shut, and about to open");
        assert!(!c.soon(100.0, 12.0).unwrap().2, "nothing but its gaze moves");
        assert!(c.soon(100.0, 19.0).unwrap().2, "about to shut");
        c.hurt.click(100.0);
        assert!(c.soon(100.1, 12.0).unwrap().2, "it hurts");
    }

    #[test]
    fn the_settings_pick_the_eye_and_its_light() {
        use crate::weird::{engine::Engine, senses::Senses, state::State};
        let cfg = crate::config::Config { weirdness: "odd", ..Default::default() };
        let state = State::load(std::env::temp_dir().join("stareback-no-such/state.json"), crate::schedule::Date { year: 2026, month: 12, day: 16 });
        let mut e = Engine::with(cfg, state, Senses::new(|| 0.0), Rng::new(4));
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            seen.insert(format!("{:?}", choose(&mut e.ctx)));
        }
        assert!(seen.len() > 4, "auto: another one each time: {seen:?}");
        e.ctx.look = ("black", "infrared");
        assert_eq!(choose(&mut e.ctx), (Person::Black, Light::Infrared));
        e.ctx.look = ("blue", "auto");
        assert!((0..50).all(|_| choose(&mut e.ctx).0 == Person::Blue));
    }
}
