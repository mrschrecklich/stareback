//! The file with the eye's pictures: a JSON header, then JPEGs. See docs/real-eye.md.
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use serde::Deserialize;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;

pub type Error = Box<dyn std::error::Error>;

/// A picture's size in the file; the eye's centre is its middle.
pub const FILE: (usize, usize) = (640, 416);
/// What of it is ever lit, and with it the tile's size: the same middle.
pub const W: usize = 448;
pub const H: usize = 290;
pub const LEFT: usize = (FILE.0 - W) / 2;
pub const TOP: usize = (FILE.1 - H) / 2;
const MAGIC: &[u8] = b"FFEYES1\n";
const KEPT: usize = 56; // decoded pictures kept, 0.9 MB each
const HANDS: usize = 2; // threads that decode

/// Whole steps of (yaw, pitch, lid, low, squeeze, pupil, soreness).
type Key = [i32; 7];

#[derive(Deserialize)]
struct Header {
    step: [f64; 7],
    #[serde(rename = "crop")]
    size: [usize; 2],
    #[serde(rename = "box")]
    area: [usize; 4],
    yaw: Vec<f64>,
    pitch: Vec<f64>,
    lid: Vec<f64>,
    shut: Vec<f64>,
    pictures: Vec<(Key, u64, usize, u64, usize)>,
    clips: HashMap<String, Clip>,
    looks: HashMap<String, Look>,
    blink: Vec<f64>,
}

/// One of 30 frames a second: the pictures whose mean it shows (none while the eye follows the
/// cursor), then yaw and pitch in degrees, lid, pupil, sway in pixels, and whether it follows.
#[derive(Deserialize, Clone, Debug)]
pub struct Frame(pub Vec<i32>, pub f64, pub f64, pub f64, pub f64, pub f64, pub f64, pub u8);

#[derive(Deserialize)]
struct Clip {
    frames: Vec<Frame>,
}

/// What makes another eye or another light of the pictures.
#[derive(Deserialize)]
struct Look {
    at: u64,
    w: usize,
    h: usize,
    rings: Vec<[[f32; 3]; 4]>,
    #[serde(skip)]
    gain: Vec<f32>, // read with the header: a visit begins without waiting for the disk
}

/// A decoded picture: red, green and blue in linear light, 65535 is 1; and in `area`, 0 to 255, how
/// much of the iris and of the ball is seen, and `whole` where it is not mixed with a lid or a lash.
pub struct Picture {
    pub rgb: [Vec<u16>; 3],
    pub iris: Vec<u8>,
    pub ball: Vec<u8>,
    pub whole: Vec<u8>, // 0 or 1
    half: OnceLock<Arc<Picture>>,
}

/// A box (x, y, width, height) on a picture with `step` pixels made one.
pub fn half([x, y, w, h]: [usize; 4], step: usize) -> [usize; 4] {
    let (x0, y0) = (x / step, y / step);
    [x0, y0, (x + w).div_ceil(step) - x0, (y + h).div_ceil(step) - y0]
}

impl Picture {
    /// It with half the pixels each way, made when it is asked for first.
    pub fn small(&self, area: [usize; 4]) -> Arc<Picture> {
        self.half.get_or_init(|| Arc::new(self.halved(area))).clone()
    }

    fn halved(&self, area: [usize; 4]) -> Picture {
        let rgb = [0, 1, 2].map(|c: usize| {
            let mut out = Vec::with_capacity(W * H / 4);
            for two in self.rgb[c].as_chunks::<{ 2 * W }>().0 {
                let (a, b) = two.split_at(W);
                let pairs = a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0);
                out.extend(pairs.map(|(a, b)| ((a[0] as u32 + a[1] as u32 + b[0] as u32 + b[1] as u32 + 2) / 4) as u16));
            }
            out
        });
        let [x0, y0, w, h] = area;
        let [hx, hy, hw, hh] = half(area, 2);
        // the four of each, 0 beyond the box
        let four = |plane: &[u8], i: usize| -> [u8; 4] {
            let (x, y) = (2 * (hx + i % hw), 2 * (hy + i / hw));
            [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| {
                let at = ((x + dx).checked_sub(x0).filter(|x| *x < w), (y + dy).checked_sub(y0).filter(|y| *y < h));
                if let (Some(x), Some(y)) = at { plane[y * w + x] } else { 0 }
            })
        };
        let mean = |plane: &[u8]| (0..hw * hh).map(|i| ((four(plane, i).iter().map(|v| *v as u32).sum::<u32>() + 2) / 4) as u8).collect();
        let whole = (0..hw * hh).map(|i| four(&self.whole, i).iter().all(|v| *v == 1) as u8).collect();
        Picture { rgb, iris: mean(&self.iris), ball: mean(&self.ball), whole, half: OnceLock::new() }
    }
}

/// Six rings of the iris from the pupil out: each makes a colour of the old one and a constant.
const RINGS: usize = 6;
pub type Rings = Vec<[[f32; 3]; 4]>;
pub type LightMap = (Vec<f32>, usize, usize, Rings);

/// What the threads need to decode a picture.
struct Shelf {
    file: File,
    base: u64,
    area: [usize; 4], // in the tile
    pictures: Vec<(Key, u64, usize, u64, usize)>,
}

type Done = (usize, Result<Arc<Picture>, String>);

#[derive(Default)]
struct Desk {
    jobs: VecDeque<usize>,
    busy: HashSet<usize>,
    done: Vec<Done>,
    closed: bool,
}

type Bell = Arc<(Mutex<Desk>, Condvar)>;

pub struct Pack {
    shelf: Arc<Shelf>,
    head: Header,
    index: HashMap<Key, usize>,
    kept: Vec<(usize, Arc<Picture>)>, // the last used at the end
    bell: Option<Bell>,               // the threads', while there are any
    broken: Option<String>,
    /// Wait for a picture that is not there yet, for tests; else do without it.
    pub patient: bool,
    pub decoded: u64,
    pub count: (u64, u64, u64), // of the lenses: pictures shown, of these incomplete, and not shown, for a stored one was late
}

impl Drop for Pack {
    fn drop(&mut self) {
        self.rest();
    }
}

impl Pack {
    /// Where the file is looked for.
    pub fn path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("STAREBACK_EYES") {
            return Some(p.into());
        }
        let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("eyes.pack")));
        [beside, Some("/usr/share/stareback/eyes.pack".into())].into_iter().flatten().find(|p| p.is_file())
    }

    pub fn open(path: &std::path::Path) -> Result<Pack, Error> {
        let file = File::open(path)?;
        let mut start = [0u8; 12];
        file.read_exact_at(&mut start, 0)?;
        if &start[..8] != MAGIC {
            return Err("not a file of eyes".into());
        }
        let n = u32::from_le_bytes([start[8], start[9], start[10], start[11]]) as usize;
        if n as u64 + 12 > file.metadata()?.len() {
            return Err("the file of eyes is cut off".into());
        }
        let mut text = vec![0; n];
        file.read_exact_at(&mut text, 12)?;
        let mut head: Header = serde_json::from_slice(&text)?;
        let [_, _, w, h] = head.area;
        let inside = |at: usize, long: usize, all: usize| long > 0 && at.checked_add(long).is_some_and(|end| end <= all);
        if head.size != [FILE.0, FILE.1] || !inside(head.area[0], w, FILE.0) || !inside(head.area[1], h, FILE.1) || head.pictures.is_empty() {
            return Err("a file of eyes of another version".into());
        }
        let area = [head.area[0].wrapping_sub(LEFT), head.area[1].wrapping_sub(TOP), w, h];
        if !inside(area[0], w, W) || !inside(area[1], h, H) {
            return Err("a file of eyes with the eye elsewhere".into());
        }
        head.area = area;
        // every part lies in the file, so nothing is read or reserved that is not there
        let room = file.metadata()?.len() - 12 - n as u64;
        let fits = |at: u64, n: u64| at.checked_add(n).is_some_and(|end| end <= room);
        let whole = head.pictures.iter().all(|p| fits(p.1, p.2 as u64) && fits(p.3, p.4 as u64))
            && head.looks.values().all(|l| {
                (2..=FILE.0).contains(&l.w) && (2..=FILE.1).contains(&l.h) && l.rings.len() == RINGS && fits(l.at, (l.w * l.h * 12) as u64)
            });
        if !whole {
            return Err("the file of eyes is cut off or damaged".into());
        }
        let index = head.pictures.iter().enumerate().map(|(i, p)| (p.0, i)).collect();
        let shelf = Shelf { file, base: 12 + n as u64, area, pictures: std::mem::take(&mut head.pictures) };
        for l in head.looks.values_mut() {
            let raw = shelf.read(l.at, l.w * l.h * 12)?;
            l.gain = raw.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        }
        Ok(Pack { shelf: Arc::new(shelf), head, index, kept: vec![], bell: None, broken: None, patient: true, decoded: 0, count: (0, 0, 0) })
    }

    /// (x, y, width, height) in the tile: outside it there is never any eyeball.
    pub fn area(&self) -> [usize; 4] {
        self.head.area
    }

    pub fn clip(&self, name: &str) -> &[Frame] {
        self.head.clips.get(name).map_or(&[], |c| &c.frames)
    }

    /// How far the lid is shut every 12.5 ms of a blink, as filmed.
    pub fn blink(&self) -> &[f64] {
        &self.head.blink
    }

    /// The light map (three factors a pixel of the whole picture, coarse: width, height) and the iris of a look.
    pub fn look(&self, name: &str) -> Option<LightMap> {
        self.head.looks.get(name).map(|l| (l.gain.clone(), l.w, l.h, l.rings.clone()))
    }

    /// The picture, if it is there. A patient pack decodes it now if it is not.
    pub fn picture(&mut self, i: usize) -> Result<Option<Arc<Picture>>, Error> {
        if let Some(k) = self.kept.iter().position(|p| p.0 == i) {
            let p = self.kept.remove(k);
            self.kept.push(p.clone());
            return Ok(Some(p.1));
        }
        if !self.patient {
            return Ok(None);
        }
        let p = Arc::new(self.shelf.decode(i)?);
        self.keep(i, p.clone());
        Ok(Some(p))
    }

    fn keep(&mut self, i: usize, p: Arc<Picture>) {
        self.decoded += 1;
        if self.kept.len() >= KEPT {
            self.kept.remove(0);
        }
        self.kept.push((i, p));
    }

    /// Have these decoded, the most urgent first, instead of what was wanted before; and take in what
    /// is ready. Never waits.
    pub fn want(&mut self, wanted: &[usize]) -> Result<(), Error> {
        if self.patient {
            return Ok(());
        }
        let bell = self.bell.get_or_insert_with(|| hire(&self.shelf)).clone();
        // what is wanted and there stays the longest
        for i in wanted.iter().rev() {
            if let Some(k) = self.kept.iter().position(|p| p.0 == *i) {
                let p = self.kept.remove(k);
                self.kept.push(p);
            }
        }
        let done = {
            let mut desk = bell.0.lock().unwrap_or_else(|e| e.into_inner());
            let done = std::mem::take(&mut desk.done);
            let there = |i: &usize| self.kept.iter().any(|k| k.0 == *i) || done.iter().any(|d| d.0 == *i);
            desk.jobs.clear();
            for i in wanted.iter().take(KEPT * 3 / 4) {
                if !there(i) && !desk.busy.contains(i) && !desk.jobs.contains(i) {
                    desk.jobs.push_back(*i);
                }
            }
            if !desk.jobs.is_empty() {
                bell.1.notify_all();
            }
            done
        };
        for (i, p) in done {
            match p {
                Ok(p) => self.keep(i, p),
                Err(e) => self.broken = Some(e),
            }
        }
        self.broken.take().map_or(Ok(()), |e| Err(e.into()))
    }

    /// Forget the decoded pictures, and let the threads go.
    pub fn rest(&mut self) {
        self.kept = vec![];
        if let Some(bell) = self.bell.take() {
            bell.0.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
            bell.1.notify_all();
        }
    }

    /// The pictures a blink at this gaze goes through.
    pub fn blinking(&self, yaw: f64, pitch: f64) -> Vec<usize> {
        let lids = self.head.lid.iter().chain(&self.head.shut).filter(|l| **l >= 0.0);
        lids.flat_map(|l| self.around(yaw, pitch, *l)).map(|a| a.0).collect()
    }

    /// The stored pictures around a gaze (degrees) and a lid: (picture, its weight, its gaze).
    pub fn around(&self, yaw: f64, pitch: f64, lid: f64) -> Vec<(usize, f32, (f64, f64))> {
        let h = &self.head;
        let lids: Vec<f64> = h.lid.iter().chain(&h.shut).copied().collect();
        let mut out: Vec<(usize, f32, (f64, f64))> = Vec::new();
        for (l, wl) in between(&lids, lid) {
            // the nearly shut eye was rendered with every other gaze only
            let every = if h.shut.contains(&l) { 2 } else { 1 };
            let (ys, ps): (Vec<f64>, Vec<f64>) =
                (h.yaw.iter().step_by(every).copied().collect(), h.pitch.iter().step_by(every).copied().collect());
            for (y, wy) in between(&ys, yaw) {
                for (p, wp) in between(&ps, pitch) {
                    let w = (wl * wy * wp) as f32;
                    if let Some(&i) = self.index.get(&self.key(y, p, l)).filter(|_| w > 0.01) {
                        out.push((i, w, (y, p)));
                    }
                }
            }
        }
        let sum: f32 = out.iter().map(|o| o.1).sum();
        out.iter_mut().for_each(|o| o.1 /= sum.max(1e-6));
        out
    }

    /// The decoded pictures nearest to a gaze, for when none of those `around` it is there yet: the
    /// ball is moved to the wanted gaze anyway. None with other lids, nor from too far off.
    pub fn nearest(&self, yaw: f64, pitch: f64, lid: f64) -> Vec<(Arc<Picture>, f32, (f64, f64))> {
        let own = self.key(yaw, pitch, lid);
        let step = self.head.step;
        let near = self.kept.iter().filter_map(|(i, p)| {
            let k = &self.shelf.pictures[*i].0;
            let gaze = (k[0] as f64 * step[0], k[1] as f64 * step[1]);
            let far = (gaze.0 - yaw).hypot(gaze.1 - pitch);
            (k[3..] == own[3..] && (k[2] as f64 * step[2] - lid).abs() < 0.06 && far < 15.0).then_some((far, p, gaze))
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, p, gaze)| (p.clone(), 1.0, gaze)).into_iter().collect()
    }

    fn key(&self, yaw: f64, pitch: f64, lid: f64) -> Key {
        let v = [yaw, pitch, lid, 0.05, 0.0, 0.2, 0.0];
        std::array::from_fn(|i| even(v[i] / self.head.step[i]))
    }
}

/// Rounded as Python does it: a half to the even neighbour.
fn even(v: f64) -> i32 {
    v.round_ties_even() as i32
}

/// The one or two of the sorted values around `v`, with their shares.
fn between(values: &[f64], v: f64) -> Vec<(f64, f64)> {
    let k = values.partition_point(|x| *x <= v);
    match (k.checked_sub(1).map(|i| values[i]), values.get(k)) {
        (Some(a), Some(&b)) => {
            let f = (v - a) / (b - a);
            vec![(a, 1.0 - f), (b, f)]
        }
        (Some(a), None) => vec![(a, 1.0)],
        (None, Some(&b)) => vec![(b, 1.0)],
        (None, None) => vec![],
    }
}

/// Threads that decode what is wanted until the desk is closed.
fn hire(shelf: &Arc<Shelf>) -> Bell {
    let bell: Bell = Default::default();
    for _ in 0..HANDS {
        let (shelf, own) = (shelf.clone(), bell.clone());
        let work = move || {
            let (desk, ring) = &*own;
            let mut now = desk.lock().unwrap_or_else(|e| e.into_inner());
            while !now.closed {
                let Some(i) = now.jobs.pop_front() else {
                    now = ring.wait(now).unwrap_or_else(|e| e.into_inner());
                    continue;
                };
                now.busy.insert(i);
                drop(now);
                let made = std::panic::catch_unwind(|| shelf.decode(i).map(Arc::new).map_err(|e| e.to_string()));
                now = desk.lock().unwrap_or_else(|e| e.into_inner());
                now.busy.remove(&i);
                now.done.push((i, made.unwrap_or_else(|_| Err("a picture of the eye is broken".into()))));
            }
        };
        // without a thread the eye stands still, which is no reason to fail
        let _ = std::thread::Builder::new().name("eyes".into()).spawn(work);
    }
    bell
}

impl Shelf {
    fn read(&self, at: u64, n: usize) -> Result<Vec<u8>, Error> {
        let mut b = vec![0; n];
        self.file.read_exact_at(&mut b, self.base + at)?;
        Ok(b)
    }

    fn decode(&self, i: usize) -> Result<Picture, Error> {
        let &(_, at, n, mask_at, mask_n) = self.pictures.get(i).ok_or("no such picture")?;
        let all = jpeg(&self.read(at, n)?, FILE.0 * FILE.1 * 3, ColorSpace::RGB)?;
        static LINEAR: OnceLock<[u16; 256]> = OnceLock::new();
        let linear = LINEAR.get_or_init(|| std::array::from_fn(|i| (super::lens::to_linear(i as f32 / 255.0) * 65535.0).round() as u16));
        let mut rgb: [Vec<u16>; 3] = std::array::from_fn(|_| vec![0; W * H]);
        for (y, row) in all.as_chunks::<{ FILE.0 * 3 }>().0.iter().skip(TOP).take(H).enumerate() {
            let [r, g, b] = &mut rgb;
            let to = y * W..(y + 1) * W;
            let to = r[to.clone()].iter_mut().zip(&mut g[to.clone()]).zip(&mut b[to]);
            for (px, ((r, g), b)) in row.as_chunks::<3>().0[LEFT..LEFT + W].iter().zip(to) {
                (*r, *g, *b) = (linear[px[0] as usize], linear[px[1] as usize], linear[px[2] as usize]);
            }
        }
        let [_, _, w, h] = self.area;
        let mut iris = jpeg(&self.read(mask_at, mask_n)?, w * h * 2, ColorSpace::Luma)?;
        let white = iris.split_off(w * h);
        let ball: Vec<u8> = iris.iter().zip(&white).map(|(i, w)| i.saturating_add(*w)).collect();
        let whole = ball.iter().map(|b| (*b as u32 * 10 >= 9 * 255) as u8).collect();
        Ok(Picture { rgb, iris, ball, whole, half: OnceLock::new() })
    }
}

fn jpeg(bytes: &[u8], want: usize, to: ColorSpace) -> Result<Vec<u8>, Error> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(to);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(bytes, options);
    let out = d.decode().map_err(|e| format!("a picture of the eye is broken: {e:?}"))?;
    if out.len() != want {
        return Err("a picture of the eye has another size".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A visit begins without the disk: only the pictures come from it, and those on threads.
    #[test]
    fn the_looks_are_read_once() {
        let small = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/eyes-small.pack");
        let copy = std::env::temp_dir().join(format!("stareback-looks-{}.pack", std::process::id()));
        std::fs::copy(small, &copy).unwrap();
        let p = Pack::open(&copy).unwrap();
        let name = p.head.looks.keys().next().unwrap().clone();
        std::fs::write(&copy, b"").unwrap(); // the same file, now empty
        let (gain, w, h, _) = p.look(&name).unwrap();
        assert!(gain.len() == w * h * 3 && gain.iter().any(|g| *g > 0.0));
        std::fs::remove_file(copy).unwrap();
    }

    #[test]
    fn neighbours_share_the_weight() {
        let v = [-6.0, 0.0, 6.0];
        assert_eq!(between(&v, 1.5), [(0.0, 0.75), (6.0, 0.25)]);
        assert_eq!(between(&v, -9.0), [(-6.0, 1.0)]);
        assert_eq!(between(&v, 9.0), [(6.0, 1.0)]);
        assert!(between(&[], 9.0).is_empty());
        assert_eq!((even(2.5), even(3.5), even(-2.5)), (2, 4, -2));
    }

    #[test]
    fn pictures_come_from_the_threads_and_nobody_waits_for_them() {
        let mut p = Pack::open(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/eyes-small.pack").as_ref()).unwrap();
        let wanted = [2, 0, 1];
        let same = p.picture(wanted[0]).unwrap().unwrap();
        p.rest();
        p.patient = false;
        assert!(p.picture(wanted[0]).unwrap().is_none());
        let t = std::time::Instant::now();
        while !wanted.iter().all(|i| p.kept.iter().any(|k| k.0 == *i)) {
            p.want(&wanted).unwrap();
            assert!(t.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(p.decoded, 1 + wanted.len() as u64, "each of them once");
        assert_eq!(p.picture(wanted[0]).unwrap().unwrap().rgb, same.rgb);
        let bell = Arc::downgrade(p.bell.as_ref().unwrap());
        p.rest();
        while bell.strong_count() > 0 {
            assert!(t.elapsed().as_secs() < 20, "the threads go");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // one that is broken is said
        while p.want(&[usize::MAX]).is_ok() {
            assert!(t.elapsed().as_secs() < 20);
        }
        p.rest();
    }

    #[test]
    fn a_wrong_file_is_refused() {
        let p = std::env::temp_dir().join(format!("stareback-pack-{}", std::process::id()));
        for text in [&b""[..], b"FFEYES1\n", b"something else entirely", b"FFEYES1\n\xff\xff\xff\x7f{}", b"FFEYES1\n\x02\0\0\0{}"] {
            std::fs::write(&p, text).unwrap();
            assert!(Pack::open(&p).is_err());
        }
        // one wrong number in a good file
        let good = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/eyes-small.pack")).unwrap();
        let n = u32::from_le_bytes(good[8..12].try_into().unwrap()) as usize;
        let head: serde_json::Value = serde_json::from_slice(&good[12..12 + n]).unwrap();
        let with = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut head = head.clone();
            change(&mut head);
            let text = serde_json::to_vec(&head).unwrap();
            let all = [&b"FFEYES1\n"[..], &(text.len() as u32).to_le_bytes(), &text, &good[12 + n..]].concat();
            std::fs::write(&p, all).unwrap();
            Pack::open(&p).is_ok()
        };
        assert!(with(&|_| ()));
        assert!(!with(&|h| h["pictures"][0][2] = (1u64 << 42).into()));
        assert!(!with(&|h| h["pictures"][0][3] = u64::MAX.into()));
        assert!(!with(&|h| h["box"][0] = u64::MAX.into()));
        assert!(!with(&|h| h["looks"]["blue-night"]["w"] = 1.into()));
        assert!(!with(&|h| h["looks"]["blue-night"]["h"] = (1u64 << 60).into()));
        assert!(!with(&|h| h["looks"]["blue-night"]["rings"].as_array_mut().unwrap().truncate(2)));
        std::fs::write(&p, &good[..good.len() - 9]).unwrap();
        assert!(Pack::open(&p).is_err(), "cut off at the end");
        std::fs::remove_file(p).unwrap();
    }
}
