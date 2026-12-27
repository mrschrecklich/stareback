//! The window at desktop level and what is drawn on it.
//!
//! Glyphs live on the X server (an XRender glyph set) and are drawn into a pixmap that is also
//! the window's background, so uncovering the window costs this program nothing. Three layers of
//! cells lie over each other: the small eyes, the text, the big eye. A layer is told what it
//! should show; `flush` draws the cells that differ, in a handful of requests sent at once.
//! Right above the small eyes lie dots, single characters placed by quarter pixels: the pupils.
use std::collections::HashMap;

use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::render::{self, ConnectionExt as _, Glyphinfo, PictOp, Picture};
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::{
    self, AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, PropMode, Rectangle, Window,
};
use x11rb::protocol::Event;
use x11rb::properties::{WmHints, WmSizeHints, WmSizeHintsSpecification};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::COPY_DEPTH_FROM_PARENT;

use crate::cover::{Cover, Rect};
use crate::display::Monitor;
use crate::font::{Bitmap, Font};
use crate::grid::{Cell, Colour, Grid, Loose, Pos};

pub type Error = Box<dyn std::error::Error>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Swarm,
    Text,
    Eye,
}

const LAYERS: usize = 3;
const MAX_INKS: usize = 512; // colours kept on the server; fades make many
const MAX_CMDS: usize = 60_000; // bytes of glyphs in one request; X takes 262140

/// A run of cells in one row: (row, first column, one past the last).
type Run = (i32, i32, i32);

/// A character off the cells: where its cell would start, in quarter pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Dot {
    x: i32,
    y: i32,
    v: Cell,
    on: (i32, i32, i32, i32), // the cells its ink touches: (r0, c0, r1, c1)
}

/// What the layers show and which cells must be drawn again. Knows nothing of X.
struct Cells {
    cols: i32,
    rows: i32,
    layers: [Vec<Option<Cell>>; LAYERS],
    dots: Vec<Option<Dot>>,
    loose: Vec<Dot>, // a scene's, in front of all
    rooms: [(i32, i32, i32, i32); LAYERS], // the part of a layer that may hold cells: (r0, c0, r1, c1)
    dirty: Vec<u32>,
    marked: Vec<bool>,
    inked: Vec<bool>, // something is drawn there now
    lit: Vec<u8>,     // which lamp's light lies there instead of the background, from 1; 0: none
}

impl Cells {
    fn new(cols: i32, rows: i32) -> Cells {
        let n = (cols * rows) as usize;
        Cells {
            cols,
            rows,
            layers: std::array::from_fn(|_| vec![None; n]),
            dots: vec![],
            loose: vec![],
            rooms: [(0, 0, 0, 0); LAYERS],
            dirty: vec![],
            marked: vec![false; n],
            inked: vec![false; n],
            lit: vec![0; n],
        }
    }

    fn set(&mut self, layer: Layer, (r, c): Pos, v: Option<Cell>) {
        if r < 0 || c < 0 || r >= self.rows || c >= self.cols {
            return;
        }
        let i = (r * self.cols + c) as usize;
        let v = v.filter(|v| v.ch != ' ');
        if self.layers[layer as usize][i] != v {
            self.layers[layer as usize][i] = v;
            self.mark(i);
        }
    }

    fn mark(&mut self, i: usize) {
        if !std::mem::replace(&mut self.marked[i], true) {
            self.dirty.push(i as u32);
        }
    }

    /// The cells of `area` (row, col, height, width) as `g` has them; the others stay.
    fn patch(&mut self, layer: Layer, (r0, c0, h, w): (i32, i32, i32, i32), g: &Grid) {
        for pos in (r0..r0 + h).flat_map(|r| (c0..c0 + w).map(move |c| (r, c))) {
            self.set(layer, pos, g.get(pos));
        }
    }

    /// Dot number `n` from now on.
    fn dot(&mut self, n: usize, new: Option<Dot>) {
        if n >= self.dots.len() {
            self.dots.resize(n + 1, None);
        }
        // one wholly off the screen has no cells to draw it with
        let new = new.filter(|d| d.on.0 < d.on.2 && d.on.1 < d.on.3);
        if self.dots[n] != new {
            let old = std::mem::replace(&mut self.dots[n], new);
            for i in old.iter().chain(&new).flat_map(|d| self.under(d)).collect::<Vec<_>>() {
                self.mark(i);
            }
        }
    }

    /// A scene's characters between the cells from now on.
    fn float(&mut self, new: Vec<Dot>) {
        let old = std::mem::replace(&mut self.loose, new);
        for n in 0..old.len().max(self.loose.len()) {
            let pair = [old.get(n).copied(), self.loose.get(n).copied()];
            if pair[0] != pair[1] {
                for i in pair.iter().flatten().flat_map(|d| self.under(d)).collect::<Vec<_>>() {
                    self.mark(i);
                }
            }
        }
    }

    /// The cells a dot touches.
    fn under(&self, d: &Dot) -> impl Iterator<Item = usize> {
        let ((r0, c0, r1, c1), cols) = (d.on, self.cols);
        (r0..r1).flat_map(move |r| (c0..c1).map(move |c| (r * cols + c) as usize))
    }

    /// Nothing of the small eyes: neither cells nor dots.
    fn wipe(&mut self) {
        for i in 0..self.marked.len() {
            if self.layers[Layer::Swarm as usize][i].take().is_some() {
                self.mark(i);
            }
        }
        for n in 0..self.dots.len() {
            self.dot(n, None);
        }
    }

    fn show(&mut self, layer: Layer, g: &Grid) {
        let (r0, c0, h, w) = g.room();
        let cut = |v: i32, max: i32| v.clamp(0, max);
        let new = (cut(r0, self.rows), cut(c0, self.cols), cut(r0 + h, self.rows), cut(c0 + w, self.cols));
        let old = std::mem::replace(&mut self.rooms[layer as usize], new);
        for r in old.0.min(new.0)..old.2.max(new.2) {
            let row = g.row(r);
            for c in old.1.min(new.1)..old.3.max(new.3) {
                let v = usize::try_from(c - c0).ok().and_then(|x| row.get(x).copied()).flatten();
                self.set(layer, (r, c), v);
            }
        }
    }

    /// The dirty cells in reading order, clean from now on. A dot is drawn whole or not at all: a
    /// second time over its own soft edges would make them darker. So where one of its cells is
    /// dirty all are, and with them those of another dot that touches one of these.
    fn take(&mut self) -> Vec<u32> {
        let mut more = !self.dirty.is_empty();
        let dots: Vec<Dot> = if more { self.all().collect() } else { vec![] };
        while std::mem::take(&mut more) {
            for d in &dots {
                let cells: Vec<usize> = self.under(d).collect();
                let marked = cells.iter().filter(|i| self.marked[**i]).count();
                if 0 < marked && marked < cells.len() {
                    cells.into_iter().for_each(|i| self.mark(i));
                    more = true;
                }
            }
        }
        let mut dirty = std::mem::take(&mut self.dirty);
        dirty.sort_unstable();
        for &i in &dirty {
            self.marked[i as usize] = false;
        }
        dirty
    }

    fn all(&self) -> impl Iterator<Item = Dot> + '_ {
        self.dots.iter().flatten().chain(&self.loose).copied()
    }

    /// The dots to draw with these cells, which `take` gave, the pupils and those in front; and
    /// which cells have ink now.
    fn redraw(&mut self, dirty: &[u32]) -> [Vec<Dot>; 2] {
        for &i in dirty {
            self.inked[i as usize] = self.lit[i as usize] > 0 || self.layers.iter().any(|l| l[i as usize].is_some());
        }
        let mut dots = [self.dots.iter().flatten().copied().collect(), self.loose.clone()];
        for d in &mut dots {
            d.retain(|d| self.under(d).next().is_some_and(|i| dirty.binary_search(&(i as u32)).is_ok()));
        }
        for i in dots.iter().flatten().flat_map(|d| self.under(d)).collect::<Vec<_>>() {
            self.inked[i] = true;
        }
        dots
    }

    /// Light of lamp `n` in the cells of `area` (row, col, height, width) but the covered ones;
    /// nowhere else. They are all drawn anew, for the light itself is another one.
    fn light(&mut self, n: usize, area: Option<(crate::grid::Area, &[bool])>) {
        let own = n as u8 + 1;
        for i in 0..self.lit.len() {
            if self.lit[i] == own {
                self.lit[i] = 0;
                self.mark(i);
            }
        }
        let Some(((r0, c0, h, w), cover)) = area else { return };
        for (k, _) in cover.iter().enumerate().take((h * w) as usize).filter(|(_, c)| !**c) {
            let (r, c) = (r0 + k as i32 / w, c0 + k as i32 % w);
            if (0..self.rows).contains(&r) && (0..self.cols).contains(&c) {
                let i = (r * self.cols + c) as usize;
                self.lit[i] = own;
                self.mark(i);
            }
        }
    }

    /// The cells of `area` that lamp `n` lights are drawn anew.
    fn relight(&mut self, n: usize, (r0, c0, h, w): crate::grid::Area) {
        for r in r0.max(0)..(r0 + h).min(self.rows) {
            for c in c0.max(0)..(c0 + w).min(self.cols) {
                let i = (r * self.cols + c) as usize;
                if self.lit[i] == n as u8 + 1 {
                    self.mark(i);
                }
            }
        }
    }

    /// Runs of neighbouring `cells` (sorted) with gaps of up to `gap` cells filled in.
    fn runs(&self, cells: impl Iterator<Item = u32>, gap: i32) -> Vec<Run> {
        let mut out: Vec<Run> = Vec::new();
        for i in cells {
            let (r, c) = (i as i32 / self.cols, i as i32 % self.cols);
            match out.last_mut() {
                Some(run) if run.0 == r && c <= run.2 + gap => run.2 = c + 1,
                _ => out.push((r, c, c + 1)),
            }
        }
        out
    }
}

const QUARTERS: i32 = 4; // a dot's places in a pixel, each way

/// A glyph on the server, and where its ink is in the cell: (x, y, width, height).
#[derive(Clone, Copy)]
struct Glyph {
    id: u16,
    ink: (i32, i32, i32, i32),
}

/// A picture that lies under the characters: small on the server, which enlarges it.
struct Lamp {
    pixmap: u32,
    picture: Picture,
    gc: u32,
    size: (u16, u16),
}

/// A strip of the window that shows what lies `by` pixels to its left; what runs out on one side
/// comes in on the other.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Strip {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub by: i32,
    pub red: i32, // the red goes so much further
}

pub struct Painter {
    cover: Cover,
    conn: RustConnection,
    root: Window,
    win: Window,
    pixmap: u32,
    canvas: Picture, // the pixmap, for XRender
    gc: u32,         // fills with the background colour, and copies
    glyphs: u32,     // the glyph set
    mask: u32,       // its picture format
    delete: u32,     // the atom WM_DELETE_WINDOW
    kind: (u32, u32), // the atoms of a window's type and of a desktop's
    font: Font,
    ids: HashMap<(char, u8), Option<Glyph>>, // a character's glyph on the server; None: no ink
    speck: ((f64, f64), (f64, f64)),         // where a small eye's pupil rests and how far it moves
    inks: HashMap<Colour, Picture>,  // one-colour pictures
    cells: Cells,
    pub updates: u64, // cells drawn
    format: u32,      // the screen's picture format
    depth: u8,
    screen: Picture, // the window, for XRender
    lamps: Vec<Option<Lamp>>, // each is made when it shines first
    red: Option<Picture>, // a mask that lets only the red through
    strips: Vec<Strip>,   // torn in the next `flush`
    torn: Vec<Strip>,     // torn in the last one
}

/// Connect to the X server: the connection and the screen's number.
pub fn connect() -> Result<(RustConnection, usize), Error> {
    Ok(x11rb::connect(None).map_err(|e| format!("cannot reach the X server: {e}"))?)
}

/// Dots per inch as Xft takes them: the `Xft.dpi` resource, else from the screen's millimetres.
pub fn dpi(conn: &RustConnection, screen: usize) -> Result<f64, Error> {
    let s = &conn.setup().roots[screen];
    let asked = conn.get_property(false, s.root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 16)?.reply()?;
    let text = String::from_utf8_lossy(&asked.value).into_owned();
    let set = text.lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok());
    let measured = s.height_in_pixels as f64 * 25.4 / s.height_in_millimeters.max(1) as f64;
    Ok(set.filter(|d| *d > 0.0).unwrap_or(measured))
}

fn channel(v: i32) -> u16 {
    v as u16 * 257
}

impl Painter {
    pub fn new(conn: RustConnection, screen: usize, m: &Monitor, mut font: Font, bg: Colour) -> Result<Painter, Error> {
        let s = conn.setup().roots[screen].clone();
        let (win, pixmap, canvas) = (conn.generate_id()?, conn.generate_id()?, conn.generate_id()?);
        let (gc, glyphs) = (conn.generate_id()?, conn.generate_id()?);
        let (x, y, w, h) = (m.x as i16, m.y as i16, m.width as u16, m.height as u16);
        // X's own colours on the usual 24-bit screen; others are asked for
        let [r, g, b] = bg.channels().map(channel);
        let pixel = conn.alloc_color(s.default_colormap, r, g, b)?.reply()?.pixel;

        conn.create_pixmap(s.root_depth, pixmap, s.root, w, h)?;
        conn.create_gc(gc, pixmap, &CreateGCAux::new().foreground(pixel).graphics_exposures(0))?;
        conn.poly_fill_rectangle(pixmap, gc, &[Rectangle { x: 0, y: 0, width: w, height: h }])?;

        let formats = conn.render_query_pict_formats()?.reply()?;
        let depths = formats.screens.iter().flat_map(|s| &s.depths).flat_map(|d| &d.visuals);
        let format = depths.filter(|v| v.visual == s.root_visual).map(|v| v.format).next();
        let format = format.ok_or("the X server has no XRender format for this screen")?;
        let is_a8 = |f: &&render::Pictforminfo| {
            f.type_ == render::PictType::DIRECT && f.depth == 8 && f.direct.alpha_mask == 255
        };
        let mask = formats.formats.iter().find(is_a8).ok_or("the X server has no 8-bit XRender format")?.id;
        conn.render_create_picture(canvas, pixmap, format, &Default::default())?;
        conn.render_create_glyph_set(glyphs, mask)?;

        let aux = CreateWindowAux::new().background_pixmap(pixmap);
        let class = xproto::WindowClass::INPUT_OUTPUT;
        conn.create_window(COPY_DEPTH_FROM_PARENT, win, s.root, x, y, w, h, 0, class, 0, &aux)?;
        let delete = dress(&conn, win, m)?;
        let atom = |name: &str| -> Result<u32, Error> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
        let kind = (atom("_NET_WM_WINDOW_TYPE")?, atom("_NET_WM_WINDOW_TYPE_DESKTOP")?);
        conn.map_window(win)?;
        let cells = Cells::new(m.width / font.cw, m.height / font.ch);
        // nothing is drawn into what is left over beside the last cells: it would never be rubbed out
        let whole = Rectangle { x: 0, y: 0, width: (cells.cols * font.cw) as u16, height: (m.height / font.ch * font.ch) as u16 };
        conn.render_set_picture_clip_rectangles(canvas, 0, 0, &[whole])?;
        let (ids, inks) = (HashMap::new(), HashMap::new());
        let (root, speck) = (s.root, font.speck());
        let window = conn.generate_id()?;
        conn.render_create_picture(window, win, format, &Default::default())?;
        let cover = Cover::new(&conn, s.root, win)?;
        Ok(Painter {
            cover,
            conn,
            root,
            win,
            pixmap,
            canvas,
            gc,
            glyphs,
            mask,
            delete,
            kind,
            font,
            ids,
            speck,
            inks,
            cells,
            updates: 0,
            format,
            depth: s.root_depth,
            screen: window,
            lamps: vec![],
            red: None,
            strips: vec![],
            torn: vec![],
        })
    }

    /// (columns, rows) of the text grid.
    pub fn size(&self) -> (i32, i32) {
        (self.cells.cols, self.cells.rows)
    }

    /// (width, height) of a cell in pixels.
    pub fn cell(&self) -> (i32, i32) {
        (self.font.cw, self.font.ch)
    }

    pub fn fd(&self) -> i32 {
        use std::os::fd::AsRawFd;
        self.conn.stream().as_raw_fd()
    }

    /// Put the window beneath every other one of its kind (the desktop icons' too).
    pub fn lower(&self) -> Result<(), Error> {
        self.conn.configure_window(self.win, &ConfigureWindowAux::new().stack_mode(xproto::StackMode::BELOW))?;
        Ok(())
    }

    /// The cursor on the whole desktop, in pixels.
    pub fn pointer(&self) -> Result<(f64, f64), Error> {
        let p = self.conn.query_pointer(self.root)?.reply()?;
        Ok((p.root_x as f64, p.root_y as f64))
    }

    /// Be told of every press of a mouse button from now on. Never of keys.
    pub fn listen(&self) -> Result<(), Error> {
        if self.conn.extension_information(xinput::X11_EXTENSION_NAME)?.is_none() {
            return Ok(());
        }
        self.conn.xinput_xi_query_version(2, 1)?.reply()?; // 2.1: they come whoever has a grab
        let mask = vec![XIEventMask::RAW_BUTTON_PRESS];
        let masks = [xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask }];
        self.conn.xinput_xi_select_events(self.root, &masks)?.check()?;
        Ok(())
    }

    /// Where the cursor is, if nothing but a desktop is under it: this window, or that of the icons.
    pub fn bare(&self) -> Result<Option<(f64, f64)>, Error> {
        let mut p = self.conn.query_pointer(self.root)?.reply()?;
        let at = (p.root_x as f64, p.root_y as f64);
        // down through the frames of the window manager
        for _ in 0..8 {
            let win = p.child;
            if win == x11rb::NONE {
                break;
            }
            if win == self.win {
                return Ok(Some(at));
            }
            // a window may be gone by now
            let kind = self.conn.get_property(false, win, self.kind.0, AtomEnum::ATOM, 0, 8)?.reply();
            if kind.is_ok_and(|k| k.value32().is_some_and(|mut v| v.any(|a| a == self.kind.1))) {
                return Ok(Some(at));
            }
            let Ok(next) = self.conn.query_pointer(win)?.reply() else { break };
            p = next;
        }
        Ok(None)
    }

    /// The solid parts of the windows above, on the whole desktop.
    pub fn covered(&mut self) -> Result<Vec<Rect>, Error> {
        self.cover.look(&self.conn)
    }

    /// Take what the X server had to say; true if the window was asked to close. `clicks` grows by the
    /// presses of the left, middle or right button; `moved`: other windows may cover it now.
    pub fn asked_to_close(&self, clicks: &mut u32, moved: &mut bool) -> Result<bool, Error> {
        while let Some(event) = self.conn.poll_for_event()? {
            *moved |= self.cover.concerns(&event);
            match event {
                Event::ClientMessage(e) if e.window == self.win && e.data.as_data32()[0] == self.delete => return Ok(true),
                Event::XinputRawButtonPress(e) if (1..=3).contains(&e.detail) => *clicks += 1,
                _ => {}
            }
        }
        Ok(false)
    }

    /// What a layer shows from the next `flush` on.
    pub fn show(&mut self, layer: Layer, g: &Grid) {
        self.cells.show(layer, g);
    }

    /// The same for a part of it: (row, col, height, width).
    pub fn patch(&mut self, layer: Layer, area: (i32, i32, i32, i32), g: &Grid) {
        self.cells.patch(layer, area, g);
    }

    /// The pupil of small eye number `n`: the cell it belongs to, and where it looks, -1 to 1 to
    /// the right and down.
    pub fn pupil(&mut self, n: usize, at: Option<(Pos, (f64, f64))>, v: Cell) -> Result<(), Error> {
        let mut new = None;
        if let Some(((row, col), gaze)) = at {
            let (cw, ch) = self.cell();
            let (home, reach) = self.speck;
            let quarters = |cell: i32, way: f64| cell * QUARTERS + (way * QUARTERS as f64).round() as i32;
            let (x, y) = (quarters(col * cw, home.0 + gaze.0 * reach.0), quarters(row * ch, home.1 + gaze.1 * reach.1));
            new = self.placed(x, y, v)?;
        }
        self.cells.dot(n, new);
        Ok(())
    }

    /// The dot of a character at `x`, `y` quarter pixels; None: it has no ink.
    fn placed(&mut self, x: i32, y: i32, v: Cell) -> Result<Option<Dot>, Error> {
        let Some(g) = self.id(v.ch, x, y)? else { return Ok(None) };
        let (cw, ch) = self.cell();
        let (x0, y0) = (x.div_euclid(QUARTERS) + g.ink.0, y.div_euclid(QUARTERS) + g.ink.1);
        let cut = |px: i32, cell: i32, max: i32| px.div_euclid(cell).clamp(0, max);
        let (rows, cols) = (self.cells.rows, self.cells.cols);
        let on = (
            cut(y0, ch, rows),
            cut(x0, cw, cols),
            cut(y0 + g.ink.3 - 1 + ch, ch, rows),
            cut(x0 + g.ink.2 - 1 + cw, cw, cols),
        );
        Ok(Some(Dot { x, y, v, on }))
    }

    /// A scene's characters between the cells from the next `flush` on. Lines and blocks stand on
    /// whole pixels: between them soft edges would show where two of them meet.
    pub fn float(&mut self, loose: &[Loose]) -> Result<(), Error> {
        let (cw, ch) = self.cell();
        let mut dots = Vec::with_capacity(loose.len());
        for l in loose {
            let step = if ('\u{2500}'..='\u{259f}').contains(&l.v.ch) { QUARTERS } else { 1 };
            let at = |v: f64, cell: i32| (v * (cell * QUARTERS / step) as f64).round() as i32 * step;
            // one wholly off the screen has no cells to draw it with
            dots.extend(self.placed(at(l.col, cw), at(l.row, ch), l.v)?.filter(|d| d.on.0 < d.on.2 && d.on.1 < d.on.3));
        }
        self.cells.float(dots);
        Ok(())
    }

    /// Nothing of the small eyes from the next `flush` on.
    pub fn wipe(&mut self) {
        self.cells.wipe();
    }

    /// Light under the characters from the next `flush` on: `tile` (0xRRGGBB, `size` wide and high)
    /// enlarged `scale` times around `centre` on the window, in the cells of `area` (row, col, height,
    /// width) that are not covered. Around the tile its rim goes on. There may be some lamps, `n` from 0.
    #[allow(clippy::too_many_arguments)]
    pub fn light(
        &mut self,
        n: usize,
        tile: &[u32],
        size: (usize, usize),
        centre: (f64, f64),
        scale: f64,
        area: (i32, i32, i32, i32),
        cover: &[bool],
    ) -> Result<(), Error> {
        while self.lamps.len() <= n {
            self.lamps.push(None); // the others may be of another size
        }
        if self.lamps[n].is_none() {
            self.lamps[n] = Some(self.lamp(size)?);
        }
        let Some(lamp) = &self.lamps[n] else { return Ok(()) };
        if lamp.size != (size.0 as u16, size.1 as u16) {
            return Err("a lamp keeps its size".into());
        }
        let (pixmap, gc, picture) = (lamp.pixmap, lamp.gc, lamp.picture);
        // rows of four bytes a pixel, in requests of less than 256 kB
        let rows = 250_000 / (size.0 * 4);
        let mut bytes = Vec::with_capacity(rows * size.0 * 4);
        for (k, part) in tile.chunks(rows * size.0).enumerate() {
            bytes.clear();
            bytes.extend(part.iter().flat_map(|v| v.to_le_bytes()));
            let (w, h, y) = (size.0 as u16, (part.len() / size.0) as u16, (k * rows) as i16);
            self.conn.put_image(xproto::ImageFormat::Z_PIXMAP, pixmap, gc, w, h, 0, y, 0, self.depth, &bytes)?;
        }
        let fixed = |v: f64| (v * 65536.0).round() as i32;
        let at = |middle: f64, size: usize| fixed(size as f64 / 2.0 - middle / scale);
        let t = render::Transform {
            matrix11: fixed(1.0 / scale),
            matrix13: at(centre.0, size.0),
            matrix22: fixed(1.0 / scale),
            matrix23: at(centre.1, size.1),
            matrix33: fixed(1.0),
            ..Default::default()
        };
        self.conn.render_set_picture_transform(picture, t)?;
        self.cells.light(n, Some((area, cover)));
        Ok(())
    }

    /// Only the pixels in `part` (x, y, width, height) of lamp `n`'s tile are other ones, where it hangs.
    pub fn relight(&mut self, n: usize, tile: &[u32], part: [usize; 4], centre: (f64, f64), scale: f64) -> Result<(), Error> {
        let Some(Some(lamp)) = self.lamps.get(n) else { return Ok(()) };
        let (wide, high) = (lamp.size.0 as usize, lamp.size.1 as usize);
        let [x, y, w, h] = part;
        let mut bytes = Vec::with_capacity(w * h * 4);
        for row in tile.chunks_exact(wide).skip(y).take(h) {
            bytes.extend(row[x..x + w].iter().flat_map(|v| v.to_le_bytes()));
        }
        let (pixmap, gc, z) = (lamp.pixmap, lamp.gc, xproto::ImageFormat::Z_PIXMAP);
        self.conn.put_image(z, pixmap, gc, w as u16, h as u16, x as i16, y as i16, 0, self.depth, &bytes)?;
        // the cells it is seen in, with the pixel beside that is mixed in
        let at = |v: f64, middle: f64, half: usize, cell: i32| ((middle + (v - half as f64 / 2.0) * scale) / cell as f64).floor() as i32;
        let (cw, ch) = (self.font.cw, self.font.ch);
        let (c0, c1) = (at(x as f64 - 1.0, centre.0, wide, cw), at((x + w) as f64 + 1.0, centre.0, wide, cw));
        let (r0, r1) = (at(y as f64 - 1.0, centre.1, high, ch), at((y + h) as f64 + 1.0, centre.1, high, ch));
        self.cells.relight(n, (r0, c0, r1 - r0 + 1, c1 - c0 + 1));
        Ok(())
    }

    /// No light from the lamps from number `n` on, from the next `flush` on.
    pub fn dark(&mut self, n: usize) {
        for n in n..self.lamps.len() {
            self.cells.light(n, None);
        }
    }

    /// No light from lamp `n` alone.
    pub fn shade(&mut self, n: usize) {
        self.cells.light(n, None);
    }

    /// The next `flush` shows these strips torn, the one after it whole again.
    pub fn tear(&mut self, strips: Vec<Strip>) {
        self.strips = strips;
    }

    /// Whether this screen can show a tile of light.
    pub fn has_light(&self) -> bool {
        self.conn.setup().image_byte_order == xproto::ImageOrder::LSB_FIRST && self.depth == 24
    }

    fn lamp(&self, size: (usize, usize)) -> Result<Lamp, Error> {
        if !self.has_light() {
            return Err("the real eye needs a screen of 24 bits".into());
        }
        let (pixmap, picture, gc) = (self.conn.generate_id()?, self.conn.generate_id()?, self.conn.generate_id()?);
        let size = (size.0 as u16, size.1 as u16);
        self.conn.create_pixmap(self.depth, pixmap, self.root, size.0, size.1)?;
        self.conn.create_gc(gc, pixmap, &CreateGCAux::new().graphics_exposures(0))?;
        let aux = render::CreatePictureAux::new().repeat(render::Repeat::PAD);
        self.conn.render_create_picture(picture, pixmap, self.format, &aux)?;
        self.conn.render_set_picture_filter(picture, b"bilinear", &[])?;
        Ok(Lamp { pixmap, picture, gc, size })
    }

    /// The mask that lets only the red through.
    fn red(&mut self) -> Result<Picture, Error> {
        if let Some(p) = self.red {
            return Ok(p);
        }
        let formats = self.conn.render_query_pict_formats()?.reply()?;
        let argb = |f: &&render::Pictforminfo| {
            f.type_ == render::PictType::DIRECT && f.depth == 32 && f.direct.alpha_mask == 255 && f.direct.red_shift == 16
        };
        let format = formats.formats.iter().find(argb).ok_or("the X server has no 32-bit XRender format")?.id;
        let (pixmap, p) = (self.conn.generate_id()?, self.conn.generate_id()?);
        self.conn.create_pixmap(32, pixmap, self.root, 1, 1)?;
        let aux = render::CreatePictureAux::new().repeat(render::Repeat::NORMAL).componentalpha(1);
        self.conn.render_create_picture(p, pixmap, format, &aux)?;
        let red = render::Color { red: 0xffff, green: 0, blue: 0, alpha: 0 };
        let all = Rectangle { x: 0, y: 0, width: 1, height: 1 };
        self.conn.render_fill_rectangles(PictOp::SRC, p, red, &[all])?;
        self.red = Some(p);
        Ok(p)
    }

    /// Show the strips on the window only; the pixmap behind it stays whole.
    fn rip(&mut self) -> Result<(), Error> {
        let mut strips = std::mem::take(&mut self.strips);
        for s in &mut strips {
            // only what lies on the window
            let (w, h) = (self.cells.cols * self.font.cw, self.cells.rows * self.font.ch);
            let (x1, y1) = ((s.x + s.w).min(w), (s.y + s.h).min(h));
            (s.x, s.y) = (s.x.max(0), s.y.max(0));
            (s.w, s.h) = (x1 - s.x, y1 - s.y);
        }
        strips.retain(|s| s.w > 0 && s.h > 0);
        if strips.is_empty() {
            return Ok(());
        }
        let red = self.red()?;
        for s in &strips {
            for (by, only_red) in [(s.by, false), (s.by + s.red, true)] {
                let by = by.rem_euclid(s.w);
                for (from, to, w) in [(s.x, s.x + by, s.w - by), (s.x + s.w - by, s.x, by)] {
                    if w <= 0 {
                        continue;
                    }
                    let (y, w, h) = (s.y as i16, w as u16, s.h as u16);
                    if only_red {
                        let (canvas, screen) = (self.canvas, self.screen);
                        self.conn.render_composite(PictOp::OVER, canvas, red, screen, from as i16, y, 0, 0, to as i16, y, w, h)?;
                    } else {
                        self.conn.copy_area(self.pixmap, self.win, self.gc, from as i16, y, to as i16, y, w, h)?;
                    }
                }
            }
        }
        self.torn = strips;
        Ok(())
    }

    /// Draw the cells that changed and send everything.
    pub fn flush(&mut self) -> Result<(), Error> {
        for s in std::mem::take(&mut self.torn) {
            let (x, y) = (s.x as i16, s.y as i16);
            self.conn.copy_area(self.pixmap, self.win, self.gc, x, y, x, y, s.w as u16, s.h as u16)?;
        }
        let dirty = self.cells.take();
        if !dirty.is_empty() {
            self.updates += dirty.len() as u64;
            self.draw(&dirty)?;
        }
        self.rip()?;
        self.conn.flush()?;
        Ok(())
    }

    fn rects(&self, runs: &[Run]) -> Vec<Rectangle> {
        let (cw, ch) = self.cell();
        let rect = |&(r, a, b): &Run| Rectangle {
            x: (a * cw) as i16,
            y: (r * ch) as i16,
            width: ((b - a) * cw) as u16,
            height: ch as u16,
        };
        runs.iter().map(rect).collect()
    }

    fn draw(&mut self, dirty: &[u32]) -> Result<(), Error> {
        // rub out what was there
        let (lit, dull) = dirty.iter().partition::<Vec<u32>, _>(|&&i| self.cells.lit[i as usize] > 0);
        let old = self.cells.runs(dull.into_iter().filter(|&i| self.cells.inked[i as usize]), 0);
        if !old.is_empty() {
            self.conn.poly_fill_rectangle(self.pixmap, self.gc, &self.rects(&old))?;
        }
        for (n, lamp) in self.lamps.iter().enumerate().filter(|_| !lit.is_empty()) {
            let Some(lamp) = lamp else { continue };
            let own = lit.iter().copied().filter(|&i| self.cells.lit[i as usize] as usize == n + 1);
            for r in joined(self.rects(&self.cells.runs(own, 0))) {
                let (x, y) = (r.x, r.y);
                self.conn.render_composite(PictOp::SRC, lamp.picture, 0u32, self.canvas, x, y, 0, 0, x, y, r.width, r.height)?;
            }
        }
        let [pupils, mut front] = self.cells.redraw(dirty);
        // the layers from the back to the front, in each one request a colour
        for layer in 0..LAYERS {
            let cells = &self.cells.layers[layer];
            let mut ink: Vec<(Colour, u32, char)> =
                dirty.iter().filter_map(|&i| cells[i as usize].map(|v| (v.colour, i, v.ch))).collect();
            ink.sort_unstable();
            for part in ink.chunk_by(|a, b| a.0 == b.0) {
                self.write(part)?;
            }
            if layer == Layer::Swarm as usize {
                for part in pupils.chunk_by(|a, b| a.v.colour == b.v.colour) {
                    self.write_dots(part)?;
                }
            }
        }
        front.sort_by_key(|d| d.v.colour);
        for part in front.chunk_by(|a, b| a.v.colour == b.v.colour) {
            self.write_dots(part)?;
        }
        // and onto the window. One copy for a compact patch, else a copy for each run
        let runs = self.cells.runs(dirty.iter().copied(), 6);
        let rects = self.rects(&patches(&runs).unwrap_or(runs));
        let (win, pixmap, gc) = (self.win, self.pixmap, self.gc);
        for r in joined(rects) {
            self.conn.copy_area(pixmap, win, gc, r.x, r.y, r.x, r.y, r.width, r.height)?;
        }
        Ok(())
    }

    /// Characters of one colour, in reading order.
    fn write(&mut self, part: &[(Colour, u32, char)]) -> Result<(), Error> {
        let (cw, ch) = self.cell();
        let cols = self.cells.cols;
        let ink = self.ink(part[0].0)?;
        let mut cmds: Vec<u8> = Vec::new();
        let mut run: Vec<u16> = Vec::new();
        let mut run_at = 0; // the cell the run starts in
        let mut pen = (0, 0); // where the last glyph left the server's pen
        // a run: count, padding, the way from the pen, then the glyphs
        let close = |cmds: &mut Vec<u8>, run: &mut Vec<u16>, at: u32, pen: &mut (i32, i32)| {
            if run.is_empty() {
                return;
            }
            let (x, y) = (at as i32 % cols * cw, at as i32 / cols * ch);
            cmds.extend([run.len() as u8, 0, 0, 0]);
            cmds.extend(((x - pen.0) as i16).to_ne_bytes());
            cmds.extend(((y - pen.1) as i16).to_ne_bytes());
            cmds.extend(run.iter().flat_map(|id| id.to_ne_bytes()));
            cmds.resize(cmds.len().next_multiple_of(4), 0);
            *pen = (x + run.len() as i32 * cw, y);
            run.clear();
        };
        for &(_, i, chr) in part {
            let Some(Glyph { id, .. }) = self.id(chr, 0, 0)? else { continue };
            let next = run_at + run.len() as u32;
            if i != next || i as i32 % cols == 0 || run.len() == 254 {
                close(&mut cmds, &mut run, run_at, &mut pen);
                if cmds.len() > MAX_CMDS {
                    self.send(ink, &cmds)?;
                    cmds.clear();
                    pen = (0, 0);
                }
                run_at = i;
            }
            run.push(id);
        }
        close(&mut cmds, &mut run, run_at, &mut pen);
        if !cmds.is_empty() {
            self.send(ink, &cmds)?;
        }
        Ok(())
    }

    /// Dots of one colour.
    fn write_dots(&mut self, part: &[Dot]) -> Result<(), Error> {
        let ink = self.ink(part[0].v.colour)?;
        let mut cmds: Vec<u8> = Vec::new();
        let mut pen = (0, 0);
        for d in part {
            let Some(g) = self.id(d.v.ch, d.x, d.y)? else { continue };
            let (x, y) = (d.x.div_euclid(QUARTERS), d.y.div_euclid(QUARTERS));
            cmds.extend([1, 0, 0, 0]);
            cmds.extend(((x - pen.0) as i16).to_ne_bytes());
            cmds.extend(((y - pen.1) as i16).to_ne_bytes());
            cmds.extend(g.id.to_ne_bytes());
            cmds.extend([0, 0]);
            pen = (x + self.font.cw, y);
        }
        self.send(ink, &cmds)
    }

    fn send(&self, ink: Picture, cmds: &[u8]) -> Result<(), Error> {
        self.conn.render_composite_glyphs16(PictOp::OVER, ink, self.canvas, 0u32, self.glyphs, 0, 0, cmds)?;
        Ok(())
    }

    /// The one-colour picture to draw with.
    fn ink(&mut self, colour: Colour) -> Result<Picture, Error> {
        if let Some(p) = self.inks.get(&colour) {
            return Ok(*p);
        }
        if self.inks.len() >= MAX_INKS {
            for (_, p) in self.inks.drain() {
                self.conn.render_free_picture(p)?;
            }
        }
        let [red, green, blue] = colour.channels().map(channel);
        let p = self.conn.generate_id()?;
        self.conn.render_create_solid_fill(p, render::Color { red, green, blue, alpha: 0xffff })?;
        self.inks.insert(colour, p);
        Ok(p)
    }

    /// The character's glyph on the server, sent there when first needed; None: it has no ink.
    /// For a dot at `x`, `y` quarter pixels it is one of 16, each drawn a little further.
    fn id(&mut self, ch: char, x: i32, y: i32) -> Result<Option<Glyph>, Error> {
        let part = |v: i32| v.rem_euclid(QUARTERS);
        let key = (ch, (part(y) * QUARTERS + part(x)) as u8);
        if let Some(id) = self.ids.get(&key) {
            return Ok(*id);
        }
        let mut b: Bitmap = self.font.glyph(ch);
        if key.1 > 0 && b.width > 0 {
            b = b.shifted(part(x) as f64 / QUARTERS as f64, part(y) as f64 / QUARTERS as f64);
        }
        let id = self.ids.len() as u16;
        let shown = b.width > 0 && id < u16::MAX;
        if shown {
            // rows are padded to four bytes; the origin is the cell's top left corner
            let mut rows = Vec::new();
            for row in b.levels.chunks(b.width as usize) {
                rows.extend(row);
                rows.resize(rows.len().next_multiple_of(4), 0);
            }
            let info = Glyphinfo {
                width: b.width as u16,
                height: b.height as u16,
                x: -b.x as i16,
                y: -b.y as i16,
                x_off: self.font.cw as i16,
                y_off: 0,
            };
            self.conn.render_add_glyphs(self.glyphs, &[id.into()], &[info], &rows)?;
        }
        let id = shown.then_some(Glyph { id, ink: (b.x, b.y, b.width, b.height) });
        self.ids.insert(key, id);
        Ok(id)
    }

    /// The picture format of the glyphs, so a test can ask whether there is one.
    pub fn mask_format(&self) -> u32 {
        self.mask
    }
}

/// The runs as one box if they fill more than half of it.
fn patches(runs: &[Run]) -> Option<Vec<Run>> {
    let (r0, r1) = (runs.first()?.0, runs.last()?.0);
    let (c0, c1) = (runs.iter().map(|r| r.1).min()?, runs.iter().map(|r| r.2).max()?);
    let filled: i32 = runs.iter().map(|r| r.2 - r.1).sum();
    (runs.len() > 1 && 2 * filled > (r1 - r0 + 1) * (c1 - c0)).then(|| (r0..=r1).map(|r| (r, c0, c1)).collect())
}

/// Rectangles right below each other with the same sides become one.
fn joined(rects: Vec<Rectangle>) -> Vec<Rectangle> {
    let mut out: Vec<Rectangle> = Vec::new();
    for r in rects {
        match out.last_mut() {
            Some(o) if o.x == r.x && o.width == r.width && o.y as i32 + o.height as i32 == r.y as i32 => {
                o.height += r.height
            }
            _ => out.push(r),
        }
    }
    out
}

/// The properties Tk gives the Python program's window: the desktop type (the window manager
/// keeps it below every normal window), names, place. Returns the atom of its close message.
fn dress(conn: &RustConnection, win: Window, m: &Monitor) -> Result<u32, Error> {
    let atom = |name: &str| -> Result<u32, Error> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
    let kind = [atom("_NET_WM_WINDOW_TYPE_DESKTOP")?];
    conn.change_property32(PropMode::REPLACE, win, atom("_NET_WM_WINDOW_TYPE")?, AtomEnum::ATOM, &kind)?;
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"stareback\0Stareback\0")?;
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"stareback")?;
    let utf8 = atom("UTF8_STRING")?;
    conn.change_property8(PropMode::REPLACE, win, atom("_NET_WM_NAME")?, utf8, b"stareback")?;
    let pid = [std::process::id()];
    conn.change_property32(PropMode::REPLACE, win, atom("_NET_WM_PID")?, AtomEnum::CARDINAL, &pid)?;
    let host = std::fs::read("/proc/sys/kernel/hostname").unwrap_or_default();
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLIENT_MACHINE, AtomEnum::STRING, host.trim_ascii())?;
    let delete = atom("WM_DELETE_WINDOW")?;
    conn.change_property32(PropMode::REPLACE, win, atom("WM_PROTOCOLS")?, AtomEnum::ATOM, &[delete])?;
    let mut hints = WmSizeHints::new();
    hints.position = Some((WmSizeHintsSpecification::UserSpecified, m.x, m.y));
    hints.size = Some((WmSizeHintsSpecification::UserSpecified, m.width, m.height));
    hints.set_normal_hints(conn, win)?;
    WmHints { input: Some(true), ..WmHints::new() }.set(conn, win)?;
    Ok(delete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{cell, hex};

    const RED: Colour = hex("#ff0000");

    #[test]
    fn only_cells_that_differ_are_drawn() {
        let mut s = Cells::new(20, 5);
        let mut g = Grid::new();
        for (p, ch) in [((1, 1), 'a'), ((1, 2), 'b'), ((3, 9), ' '), ((-1, 3), 'x'), ((2, 25), 'y')] {
            g.set(p, ch, RED);
        }
        s.show(Layer::Text, &g);
        assert_eq!(s.take(), [21, 22]);
        s.show(Layer::Text, &g.clone());
        assert!(s.take().is_empty());
        g.remove((1, 1));
        g.set((4, 0), 'z', RED);
        s.show(Layer::Text, &g);
        s.set(Layer::Eye, (1, 2), Some(cell('b', RED)));
        assert_eq!(s.take(), [21, 22, 80]);
        s.show(Layer::Text, &Grid::new());
        assert_eq!(s.take(), [22, 80]);
        assert!(s.layers[1].iter().all(|v| v.is_none()) && s.layers[2][22].is_some());
    }

    /// What the pixmap holds after some flushes: each cell's characters, and the dots over it with
    /// how often each was drawn there. Drawn as `Painter::draw` does it.
    type Screen = Vec<(Vec<Cell>, Vec<(i32, i32, char)>)>;

    fn flush(s: &mut Cells, on: &mut Screen) {
        let dirty = s.take();
        for &i in dirty.iter().filter(|i| s.inked[**i as usize]) {
            on[i as usize] = Default::default();
        }
        let dots = s.redraw(&dirty).concat();
        for &i in &dirty {
            on[i as usize].0.extend(s.layers.iter().filter_map(|l| l[i as usize]));
        }
        for d in dots {
            for i in s.under(&d) {
                on[i].1.push((d.x, d.y, d.v.ch));
            }
        }
    }

    #[test]
    fn a_dot_that_moves_leaves_nothing_behind() {
        let (rows, cols) = (8, 16);
        let mut s = Cells::new(cols, rows);
        let mut on: Screen = vec![Default::default(); (rows * cols) as usize];
        let mut rng = crate::rng::Rng::new(3);
        let one = |rng: &mut crate::rng::Rng, ch| {
            // cells of 40x80 quarter pixels, ink as big as a cell: up to four cells
            let (x, y) = (rng.randrange(cols * 40), rng.randrange(rows * 80));
            let on = (y / 80, x / 40, ((y + 79) / 80 + 1).min(rows), ((x + 39) / 40 + 1).min(cols));
            Dot { x, y, v: cell(ch, RED), on }
        };
        let any = |rng: &mut crate::rng::Rng| (0..rng.randrange(5)).map(|_| one(rng, 'm')).collect::<Vec<_>>();
        for round in 0..4000 {
            for _ in 0..rng.randint(1, 4) {
                let pos = (rng.randrange(rows), rng.randrange(cols));
                let layer = *rng.choice(&[Layer::Swarm, Layer::Text, Layer::Eye]);
                match rng.randrange(6) {
                    0 => s.set(layer, pos, None),
                    1 => s.set(layer, pos, Some(cell(*rng.choice(&['a', 'b']), RED))),
                    2 => s.dot(rng.randrange(6) as usize, None),
                    3 if round % 500 == 0 => s.wipe(),
                    3 => s.float(any(&mut rng)),
                    _ => s.dot(rng.randrange(6) as usize, Some(one(&mut rng, 'o'))),
                }
            }
            flush(&mut s, &mut on);
            // the same as if everything were drawn anew on an empty screen
            for (i, (cells, dots)) in on.iter_mut().enumerate() {
                let want: Vec<Cell> = s.layers.iter().filter_map(|l| l[i]).collect();
                assert_eq!(*cells, want, "round {round}, cell {i}");
                let mut want: Vec<_> = s.all().filter(|d| s.under(d).any(|c| c == i)).map(|d| (d.x, d.y, d.v.ch)).collect();
                want.sort_unstable();
                dots.sort_unstable();
                assert_eq!(*dots, want, "round {round}, dots over cell {i}");
                assert_eq!(s.inked[i], !(cells.is_empty() && dots.is_empty()));
            }
        }
    }

    #[test]
    fn a_dot_at_rest_costs_nothing() {
        let mut s = Cells::new(10, 5);
        let d = Dot { x: 50, y: 90, v: cell('o', RED), on: (1, 1, 2, 3) };
        s.dot(3, Some(d));
        assert_eq!(s.take(), [11, 12]);
        s.dot(3, Some(d));
        s.dot(0, None);
        assert!(s.take().is_empty());
        s.set(Layer::Text, (1, 2), Some(cell('x', RED)));
        assert_eq!(s.take(), [11, 12], "a dot is drawn whole");
        s.dot(3, Some(Dot { on: (1, 1, 1, 3), ..d })); // off the screen
        assert_eq!((s.take(), s.dots[3]), (vec![11, 12], None));
        s.set(Layer::Swarm, (0, 0), Some(cell('x', RED)));
        s.wipe();
        assert_eq!(s.take(), [0]);
        assert!(s.layers[0].iter().all(|v| v.is_none()));
    }

    #[test]
    fn light_is_drawn_anew_each_time_and_rubbed_out_after() {
        let mut s = Cells::new(10, 5);
        let cover = [false, true, false, false];
        s.light(0, Some(((1, 1, 2, 2), &cover)));
        assert_eq!(s.take(), [11, 21, 22]);
        s.redraw(&[11, 21, 22]);
        assert!(s.inked[11] && !s.inked[12]);
        s.light(0, Some(((-1, 9, 2, 2), &[false; 4]))); // only one of them is on the screen
        assert_eq!(s.take(), [9, 11, 21, 22]);
        assert_eq!(s.lit.iter().filter(|l| **l > 0).count(), 1);
        s.light(1, Some(((4, 0, 1, 1), &[false])));
        assert_eq!(s.take(), [40], "another lamp leaves the first one alone");
        s.redraw(&[40]);
        s.light(1, None);
        assert_eq!(s.take(), [40]);
        s.redraw(&[40]);
        s.redraw(&[9, 11, 21, 22]);
        s.light(0, None);
        assert_eq!(s.take(), [9]);
        assert!(s.inked[9] && !s.inked[11], "it is still there and must be rubbed out");
    }

    #[test]
    fn a_part_of_the_light_is_drawn_anew_where_it_shows() {
        let mut s = Cells::new(10, 5);
        s.light(0, Some(((1, 1, 3, 4), &[false, false, true, false, false, false, false, false, false, false, false, false])));
        s.take();
        s.relight(0, (1, 2, 2, 3)); // the third cell of the first row is covered
        assert_eq!(s.take(), [12, 14, 22, 23, 24]);
        s.relight(0, (3, 4, 9, 9)); // beyond the light and the screen
        assert_eq!(s.take(), [34]);
        s.relight(1, (0, 0, 5, 10)); // another lamp's
        assert!(s.take().is_empty());
    }

    #[test]
    fn runs_join_over_small_gaps_and_never_over_a_row_s_end() {
        let s = Cells::new(10, 5);
        let cells = [1u32, 2, 5, 9, 10, 11];
        assert_eq!(s.runs(cells.into_iter(), 0), [(0, 1, 3), (0, 5, 6), (0, 9, 10), (1, 0, 2)]);
        assert_eq!(s.runs(cells.into_iter(), 3), [(0, 1, 10), (1, 0, 2)]);
        assert_eq!(patches(&[(0, 0, 4), (1, 1, 4)]).unwrap(), [(0, 0, 4), (1, 0, 4)]);
        assert!(patches(&[(0, 0, 1), (4, 9, 10)]).is_none());
        let r = |x, y| Rectangle { x, y, width: 5, height: 2 };
        assert_eq!(joined(vec![r(0, 0), r(0, 2), r(1, 4)]).len(), 2);
    }
}
