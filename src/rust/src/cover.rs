//! What of the wallpaper is covered by windows, so that nothing is computed for what nobody sees.
//!
//! A window covers with the part it calls solid itself (`_NET_WM_OPAQUE_REGION`; its shadow and round
//! corners are not in it), or with all of itself if it names none and cannot be seen through. Under GNOME
//! minimised windows and those of other workspaces stay mapped, so their state is asked for. Whatever is
//! unclear covers nothing. Of a window only its place and these properties are read, never its title.
use std::collections::HashSet;

use x11rb::connection::RequestConnection;
use x11rb::protocol::shape::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, MapState, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::paint::Error;
use crate::weird::scene::Area;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// The pixels of an area of cells, each (width, height) large.
    pub fn of((row, col, h, w): Area, (cw, ch): (i32, i32)) -> Rect {
        Rect { x: col * cw, y: row * ch, w: w * cw, h: h * ch }
    }

    /// What two have in common.
    pub fn meet(self, o: Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (w, h) = ((self.x + self.w).min(o.x + o.w) - x, (self.y + self.h).min(o.y + o.h) - y);
        (w > 0 && h > 0).then_some(Rect { x, y, w, h })
    }
}

/// Whether anything of these cells can be seen on a screen of (width, height) pixels, beside the `solid`
/// ones. What is beyond the edge cannot: the light of a real eye may reach there.
pub fn cells_show(area: Area, cell: (i32, i32), (w, h): (i32, i32), solid: &[Rect]) -> bool {
    Rect::of(area, cell).meet(Rect { x: 0, y: 0, w, h }).is_some_and(|part| shows(part, solid))
}

/// Whether anything of `part` is left beside the `solid` ones.
pub fn shows(part: Rect, solid: &[Rect]) -> bool {
    if part.w <= 0 || part.h <= 0 {
        return false;
    }
    let Some((i, m)) = solid.iter().enumerate().find_map(|(i, s)| Some((i, part.meet(*s)?))) else { return true };
    let rest = &solid[i + 1..];
    let below = m.y + m.h;
    let right = m.x + m.w;
    [
        Rect { h: m.y - part.y, ..part },
        Rect { y: below, h: part.y + part.h - below, ..part },
        Rect { x: part.x, y: m.y, w: m.x - part.x, h: m.h },
        Rect { x: right, y: m.y, w: part.x + part.w - right, h: m.h },
    ]
    .into_iter()
    .any(|p| shows(p, rest))
}

/// What the X server says of a window.
#[derive(Clone, Debug, Default)]
pub struct Told {
    pub at: (i32, i32), // on the whole desktop
    pub size: (i32, i32),
    pub depth: u8,
    pub mapped: bool,
    pub shaped: bool,
    pub desktop_kind: bool, // the wallpaper's or the icons' own kind
    pub hidden: bool,       // minimised
    pub normal: bool,       // WM_STATE
    pub workspace: Option<u32>,
    pub opacity: Option<u32>,
    pub solid: Option<Vec<Rect>>, // of its own pixels; None: it does not say
    pub frame: Option<Rect>, // the window manager's around it, title bar and all, if that is solid; on the desktop
    within: Option<Rect>, // the window it is in, solid or not
}

/// Of the windows above the wallpaper, what cannot be seen through.
pub fn solid(windows: &[Told], workspace: Option<u32>) -> Vec<Rect> {
    let here = |w: &Told| match (w.workspace, workspace) {
        (Some(w), Some(now)) => w == now || w == u32::MAX, // MAX: on all of them
        (_, None) => true,                                 // there are none
        (None, _) => false,
    };
    let covers = |w: &&Told| {
        let there = w.mapped && w.normal && !w.hidden && !w.desktop_kind;
        there && here(w) && w.opacity.is_none_or(|o| o == u32::MAX)
    };
    let mut out = Vec::new();
    for w in windows.iter().filter(covers) {
        let all = Rect { x: 0, y: 0, w: w.size.0, h: w.size.1 };
        let parts = match &w.solid {
            Some(parts) => parts.iter().filter_map(|p| p.meet(all)).collect(),
            None if w.depth != 32 && !w.shaped => vec![all],
            None => vec![],
        };
        // a frame counts only round a window that is solid all over
        if let Some(frame) = w.frame.filter(|_| parts == [all]) {
            out.push(frame);
            continue;
        }
        let parts = parts.iter().map(|p| Rect { x: p.x + w.at.0, y: p.y + w.at.1, ..*p });
        // the frame may have shrunk already, and nothing shows beyond it
        out.extend(parts.filter_map(|p| w.within.map_or(Some(p), |f| p.meet(f))));
    }
    out
}

const NAMES: [&str; 9] = [
    "_NET_CLIENT_LIST_STACKING",
    "_NET_CURRENT_DESKTOP",
    "_NET_WM_WINDOW_TYPE",
    "_NET_WM_WINDOW_TYPE_DESKTOP",
    "_NET_WM_STATE",
    "_NET_WM_STATE_HIDDEN",
    "WM_STATE",
    "_NET_WM_DESKTOP",
    "_NET_WM_OPAQUE_REGION",
];
// their places in it
const LIST: usize = 0;
const NOW: usize = 1;
const KIND: usize = 2;
const DESKTOP: usize = 3;
const STATE: usize = 4;
const HIDDEN: usize = 5;
const WM_STATE: usize = 6;
const WORKSPACE: usize = 7;
const SOLID: usize = 8;

/// Asks the X server, and is told when it should ask again.
pub struct Cover {
    root: Window,
    own: Window,
    atoms: [u32; 9],
    opacity: u32,
    shapes: bool,
    known: HashSet<Window>, // these tell when they change
    frames: HashSet<Window>, // and these: a window manager hands the opacity on to its frame a moment later
}

impl Cover {
    pub fn new(conn: &RustConnection, root: Window, own: Window) -> Result<Cover, Error> {
        let atom = |name: &str| -> Result<u32, Error> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
        let mut atoms = [0; 9];
        for (a, name) in atoms.iter_mut().zip(NAMES) {
            *a = atom(name)?;
        }
        let shapes = conn.extension_information(x11rb::protocol::shape::X11_EXTENSION_NAME)?.is_some();
        let mask = EventMask::PROPERTY_CHANGE | EventMask::SUBSTRUCTURE_NOTIFY;
        conn.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(mask))?;
        Ok(Cover { root, own, atoms, opacity: atom("_NET_WM_WINDOW_OPACITY")?, shapes, known: HashSet::new(), frames: HashSet::new() })
    }

    /// Whether after this event other parts of the wallpaper may be covered.
    pub fn concerns(&self, event: &Event) -> bool {
        match event {
            Event::PropertyNotify(e) if e.window == self.root => e.atom == self.atoms[LIST] || e.atom == self.atoms[NOW],
            Event::PropertyNotify(e) => {
                e.atom == self.opacity || [KIND, STATE, WM_STATE, WORKSPACE, SOLID].iter().any(|k| e.atom == self.atoms[*k])
            }
            Event::ConfigureNotify(e) => e.window != self.own,
            Event::MapNotify(_) | Event::UnmapNotify(_) | Event::DestroyNotify(_) => true,
            _ => false,
        }
    }

    /// The solid parts of the windows above the wallpaper, on the whole desktop.
    pub fn look(&mut self, conn: &RustConnection) -> Result<Vec<Rect>, Error> {
        let a = self.atoms;
        let get = |win: Window, name: u32, kind: u32, n: u32| conn.get_property(false, win, name, kind, 0, n);
        let (window, cardinal, atom) = (AtomEnum::WINDOW.into(), AtomEnum::CARDINAL.into(), AtomEnum::ATOM.into());
        let list = get(self.root, a[LIST], window, 4096)?;
        let now = get(self.root, a[NOW], cardinal, 1)?;
        let list: Vec<Window> = list.reply()?.value32().map_or(vec![], |v| v.collect());
        let now = now.reply()?.value32().and_then(|mut v| v.next());
        // from the lowest up: ours is among them
        let above = list.iter().position(|w| *w == self.own).map_or(&list[..], |i| &list[i + 1..]);
        self.known.retain(|w| above.contains(w));
        // its size too: inside its frame it changes after the frame, and only the window itself tells
        let mask = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
        for w in above {
            if self.known.insert(*w) {
                // before it is asked: what changes in between is told
                conn.change_window_attributes(*w, &ChangeWindowAttributesAux::new().event_mask(mask))?;
            }
        }
        let clear = |p: Option<x11rb::protocol::xproto::GetPropertyReply>| {
            p.and_then(|p| p.value32().and_then(|mut v| v.next())).is_some_and(|o| o != u32::MAX)
        };
        // all questions first, then the answers: one way to the server and back
        let mut asked = Vec::new();
        for &w in above {
            asked.push((
                (conn.get_geometry(w)?, conn.translate_coordinates(w, self.root, 0, 0)?, conn.get_window_attributes(w)?),
                (get(w, a[KIND], atom, 16)?, get(w, a[STATE], atom, 32)?, get(w, a[WM_STATE], a[WM_STATE], 1)?),
                (get(w, a[WORKSPACE], cardinal, 1)?, get(w, self.opacity, cardinal, 1)?, get(w, a[SOLID], cardinal, 1024)?),
                (if self.shapes { Some(conn.shape_query_extents(w)?) } else { None }, conn.query_tree(w)?),
            ));
        }
        let (mut told, mut frames, mut listening) = (Vec::new(), Vec::new(), HashSet::new());
        for ((geometry, place, attributes), (kind, state, wm), (workspace, opacity, region), (shape, tree)) in asked {
            let all = |p: Result<x11rb::protocol::xproto::GetPropertyReply, _>| -> Option<Vec<u32>> {
                p.ok().filter(|p: &x11rb::protocol::xproto::GetPropertyReply| p.type_ != 0)?.value32().map(|v| v.collect())
            };
            let one = |v: Option<Vec<u32>>| v.and_then(|v| v.first().copied());
            let (kind, state, wm) = (all(kind.reply()), all(state.reply()), one(all(wm.reply())));
            let (workspace, opacity, region) = (one(all(workspace.reply())), one(all(opacity.reply())), all(region.reply()));
            let shape = shape.map(|s| s.reply());
            let parent = tree.reply().ok().map(|t| t.parent).filter(|p| *p != self.root && *p != x11rb::NONE);
            // it may be gone by now
            let (Ok(g), Ok(p), Ok(at)) = (geometry.reply(), place.reply(), attributes.reply()) else { continue };
            if let Some(p) = parent.filter(|p| listening.insert(*p) && !self.frames.contains(p)) {
                conn.change_window_attributes(p, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
            }
            frames.push(match parent {
                Some(p) => Some((
                    p,
                    (conn.get_geometry(p)?, conn.translate_coordinates(p, self.root, 0, 0)?),
                    if self.shapes { Some(conn.shape_query_extents(p)?) } else { None },
                    (get(p, self.opacity, cardinal, 1)?, conn.query_tree(p)?),
                )),
                None => None,
            });
            told.push(Told {
                frame: None,
                within: None,
                at: (p.dst_x.into(), p.dst_y.into()),
                size: (g.width.into(), g.height.into()),
                depth: g.depth,
                mapped: at.map_state == MapState::VIEWABLE,
                shaped: shape.is_some_and(|s| s.map_or(true, |s| s.bounding_shaped)),
                desktop_kind: kind.is_some_and(|k| k.contains(&a[DESKTOP])),
                hidden: state.is_some_and(|s| s.contains(&a[HIDDEN])),
                normal: wm == Some(1),
                workspace,
                opacity,
                solid: region.map(|r| {
                    r.as_chunks().0.iter().map(|&[x, y, w, h]| Rect { x: x as i32, y: y as i32, w: w as i32, h: h as i32 }).collect()
                }),
            });
        }
        self.frames = listening;
        for (t, frame) in told.iter_mut().zip(frames) {
            let Some((window, (geometry, place), shape, (opacity, tree))) = frame else { continue };
            let shaped = shape.is_some_and(|s| s.reply().map_or(true, |s| s.bounding_shaped));
            // tools that make a window see-through may do it to the outermost one
            let mut sheer = clear(opacity.reply().ok());
            let (mut inner, mut outer) = (window, tree.reply().ok().map(|t| t.parent));
            for _ in 0..4 {
                let Some(p) = outer.filter(|p| ![self.root, x11rb::NONE, inner].contains(p)) else { break };
                sheer |= clear(get(p, self.opacity, cardinal, 1)?.reply().ok());
                (inner, outer) = (p, conn.query_tree(p)?.reply().ok().map(|t| t.parent));
            }
            if sheer {
                t.opacity = Some(0);
            }
            let (Ok(g), Ok(p)) = (geometry.reply(), place.reply()) else { continue };
            let r = Rect { x: p.dst_x.into(), y: p.dst_y.into(), w: g.width.into(), h: g.height.into() };
            let own = Rect { x: t.at.0, y: t.at.1, w: t.size.0, h: t.size.1 };
            t.within = Some(r);
            t.frame = Some(r).filter(|r| g.depth != 32 && !shaped && r.meet(own) == Some(own));
        }
        Ok(solid(&told, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PART: Rect = Rect { x: 100, y: 100, w: 200, h: 100 };

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn window(depth: u8) -> Told {
        Told { size: (800, 600), depth, mapped: true, normal: true, workspace: Some(0), ..Told::default() }
    }

    #[test]
    fn a_part_shows_until_all_of_it_is_covered() {
        assert!(shows(PART, &[]));
        assert!(!shows(PART, &[PART]));
        assert!(!shows(PART, &[rect(0, 0, 1000, 1000)]));
        assert!(shows(PART, &[rect(0, 0, 299, 1000)]), "one column of pixels is left");
        assert!(shows(PART, &[rect(300, 0, 50, 1000)]), "it only touches");
        // two halves, and with a gap of one pixel between them
        assert!(!shows(PART, &[rect(0, 0, 200, 500), rect(200, 0, 200, 500)]));
        assert!(shows(PART, &[rect(0, 0, 199, 500), rect(200, 0, 200, 500)]));
        // a hole in the middle
        let ring = [rect(0, 0, 500, 120), rect(0, 180, 500, 100), rect(0, 0, 150, 500), rect(250, 0, 200, 500)];
        assert!(shows(PART, &ring));
        assert!(!shows(PART, &[&ring[..], &[rect(150, 120, 100, 60)]].concat()));
        assert!(!shows(rect(5, 5, 0, 9), &[]), "nothing is there to be seen");
    }

    #[test]
    fn what_is_beyond_the_edge_is_not_seen() {
        let covered = [rect(0, 0, 1000, 500)];
        assert!(!cells_show((-5, 10, 60, 40), (10, 10), (1000, 500), &covered));
        assert!(cells_show((-5, 10, 60, 40), (10, 10), (1000, 500), &[rect(0, 0, 1000, 499)]));
        assert!(!cells_show((60, 10, 5, 5), (10, 10), (1000, 500), &[]));
    }

    /// Against counting pixels, on many random windows.
    #[test]
    fn it_is_right_for_any_windows() {
        let mut rng = crate::rng::Rng::new(4);
        for _ in 0..3000 {
            let n = rng.randint(0, 6);
            let solid: Vec<Rect> = (0..n)
                .map(|_| rect(rng.randint(-4, 14), rng.randint(-4, 14), rng.randint(1, 14), rng.randint(1, 14)))
                .collect();
            let part = rect(2, 3, 9, 7);
            let inside = |s: &Rect, x: i32, y: i32| (s.x..s.x + s.w).contains(&x) && (s.y..s.y + s.h).contains(&y);
            let left = (2..11).any(|x| (3..10).any(|y| !solid.iter().any(|s| inside(s, x, y))));
            assert_eq!(shows(part, &solid), left, "{solid:?}");
        }
    }

    #[test]
    fn a_window_covers_with_what_it_calls_solid() {
        let shadow = Told { at: (50, 60), solid: Some(vec![rect(26, 23, 700, 500)]), ..window(32) };
        assert_eq!(solid(std::slice::from_ref(&shadow), Some(0)), [rect(76, 83, 700, 500)]);
        let boasts = Told { solid: Some(vec![rect(-10, 0, 5000, 100)]), ..shadow };
        assert_eq!(solid(&[boasts], Some(0)), [rect(50, 60, 800, 100)], "no more than there is of it");
        assert_eq!(solid(&[Told { solid: Some(vec![]), ..window(24) }], Some(0)), [], "nothing, it says");
        assert_eq!(solid(&[window(24)], Some(0)), [rect(0, 0, 800, 600)]);
        assert_eq!(solid(&[window(32)], Some(0)), [], "it may be see-through");
    }

    #[test]
    fn a_solid_frame_covers_with_its_title_bar() {
        let frame = Some(rect(-1, -20, 802, 621));
        assert_eq!(solid(&[Told { frame, ..window(24) }], Some(0)), [rect(-1, -20, 802, 621)]);
        assert_eq!(solid(&[Told { frame, ..window(32) }], Some(0)), [], "what is in it may be see-through");
        let round = Told { frame, solid: Some(vec![rect(5, 5, 100, 100)]), ..window(32) };
        assert_eq!(solid(&[round], Some(0)), [rect(5, 5, 100, 100)]);
        assert_eq!(solid(&[Told { frame, hidden: true, ..window(24) }], Some(0)), []);
    }

    #[test]
    fn a_window_ends_where_its_frame_does() {
        let within = Some(rect(0, 0, 300, 200));
        assert_eq!(solid(&[Told { within, ..window(24) }], Some(0)), [rect(0, 0, 300, 200)]);
        assert_eq!(solid(&[Told { within: Some(rect(900, 0, 9, 9)), ..window(24) }], Some(0)), []);
    }

    #[test]
    fn what_is_not_there_or_unclear_covers_nothing() {
        let w = || window(24);
        for (why, w) in [
            ("minimised, GNOME leaves it mapped", Told { hidden: true, ..w() }),
            ("not normal", Told { normal: false, ..w() }),
            ("not mapped", Told { mapped: false, ..w() }),
            ("on another workspace", Told { workspace: Some(1), ..w() }),
            ("on nobody knows which", Told { workspace: None, ..w() }),
            ("the desktop's icons", Told { desktop_kind: true, ..w() }),
            ("see-through", Told { opacity: Some(0xe000_0000), ..w() }),
            ("round", Told { shaped: true, ..w() }),
        ] {
            assert_eq!(solid(&[w], Some(0)), [], "{why}");
        }
        assert_eq!(solid(&[Told { workspace: Some(u32::MAX), ..w() }], Some(3)).len(), 1, "on all workspaces");
        assert_eq!(solid(&[Told { workspace: None, ..w() }], None).len(), 1, "there are no workspaces");
        assert_eq!(solid(&[Told { opacity: Some(u32::MAX), ..w() }], Some(0)).len(), 1);
    }
}
