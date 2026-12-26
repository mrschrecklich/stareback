//! Counts keys and clicks and sees which program is in front. Runs only with Watch on.
//!
//! It is a process of its own: this program started again with `HELPER` as its first argument. It
//! prints one JSON line a second when something changed:
//!     {"keys": 12, "clicks": 3, "app": "firefox", "site": "", "file": ""}
//!
//! What it does not do: read which key was pressed. X sends the key with every event; this looks
//! only at an event's type, and for a mouse button (never for a key) at its number, to leave the
//! scroll wheel out. A window's title goes no further than `usage::seen`. Nothing is stored here.
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xinput::{self, ConnectionExt as _, Device, EventMask, XIEventMask};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

use crate::NAME;

use super::usage::{never_words, seen, Report, Seen};

pub const HELPER: &str = "--watch-helper";
const NEVER: &str = "STAREBACK_NEVER"; // how the never-mention list reaches the helper
const GENERIC_EVENT: u8 = 35;
const CLICKS: [u32; 5] = [1, 2, 3, 8, 9]; // 4-7 are the scroll wheel

type Error = Box<dyn std::error::Error>;

struct Listener {
    conn: RustConnection,
    root: Window,
    active: Atom,
    name: Atom,
    opcode: u8, // the X Input extension's
}

/// What one raw X event adds: (keys, clicks). Of a key's event only the type is looked at.
fn count(event: &[u8], opcode: u8) -> (i64, i64) {
    if event.len() < 32 || event[0] & 0x7f != GENERIC_EVENT || event[1] != opcode {
        return (0, 0);
    }
    match u16::from_ne_bytes([event[8], event[9]]) {
        xinput::RAW_KEY_PRESS_EVENT => (1, 0), // that is all: the rest stays unread
        xinput::RAW_BUTTON_PRESS_EVENT => {
            let button = u32::from_ne_bytes([event[16], event[17], event[18], event[19]]);
            (0, CLICKS.contains(&button) as i64)
        }
        _ => (0, 0),
    }
}

impl Listener {
    fn new() -> Result<Listener, Error> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let active = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
        let name = conn.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
        let ext = conn.extension_information(xinput::X11_EXTENSION_NAME)?.ok_or("no X Input extension")?;
        conn.xinput_xi_query_version(2, 1)?.reply()?; // 2.1: raw events come whoever has a grab
        let mask = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_BUTTON_PRESS;
        let masks = [EventMask { deviceid: Device::ALL_MASTER.into(), mask: vec![mask] }];
        conn.xinput_xi_select_events(root, &masks)?.check()?;
        Ok(Listener { conn, root, active, name, opcode: ext.major_opcode })
    }

    /// (keys, clicks) since the last call.
    fn drain(&self) -> Result<(i64, i64), Error> {
        let mut sum = (0, 0);
        while let Some(event) = self.conn.poll_for_raw_event()? {
            let (keys, clicks) = count(&event, self.opcode);
            sum = (sum.0 + keys, sum.1 + clicks);
        }
        Ok(sum)
    }

    /// A window's property as bytes; empty for a window that has just closed.
    fn property(&self, win: Window, atom: Atom, kind: AtomEnum, longs: u32) -> Vec<u8> {
        let asked = self.conn.get_property(false, win, atom, kind, 0, longs);
        asked.ok().and_then(|c| c.reply().ok()).map_or(vec![], |r| r.value)
    }

    /// (program, title) of the active window.
    fn front(&self) -> (String, String) {
        let raw = self.property(self.root, self.active, AtomEnum::ANY, 1);
        let win = <[u8; 4]>::try_from(raw).map_or(0, u32::from_ne_bytes);
        if win == 0 {
            return Default::default();
        }
        // WM_CLASS is two texts, each ended by a zero: the instance and the class
        let class = self.property(win, AtomEnum::WM_CLASS.into(), AtomEnum::ANY, 256);
        let app = class.split(|b| *b == 0).nth(1).unwrap_or_default();
        let title = self.property(win, self.name, AtomEnum::ANY, 1024);
        (String::from_utf8_lossy(app).into_owned(), String::from_utf8_lossy(&title).into_owned())
    }
}

/// The helper: watches until the wallpaper is gone.
pub fn helper(mode: &str) -> Result<(), Error> {
    // SAFETY: plain calls; the first asks to end with the wallpaper
    let parent = unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
        libc::getppid()
    };
    let ear = Listener::new().map_err(|e| format!("cannot watch: {e}"))?;
    let never = never_words(&std::env::var(NEVER).unwrap_or_default());
    let mut last: Option<Seen> = None;
    // SAFETY: a plain call
    while unsafe { libc::getppid() } == parent {
        let (keys, clicks) = ear.drain()?;
        // the title is read in basic too, only to tell a private window; it stays in this process
        let (app, title) = ear.front();
        let seen = seen(&app, &title, &never, mode == "full");
        if keys > 0 || clicks > 0 || last.as_ref() != Some(&seen) {
            last = Some(seen.clone());
            let line = Report { keys, clicks, seen }.to_json();
            if writeln!(std::io::stdout(), "{line}").is_err() {
                return Ok(()); // nobody listens any more
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

/// The wallpaper's end: starts the helper and reads its lines without waiting.
pub struct Watch {
    child: Option<(Child, ChildStdout)>, // None: the helper is gone, nothing is counted
    buffer: Vec<u8>,
}

impl Watch {
    pub fn new(mode: &str, never: &str) -> Watch {
        Watch { child: Watch::start(mode, never).ok(), buffer: vec![] }
    }

    fn start(mode: &str, never: &str) -> std::io::Result<(Child, ChildStdout)> {
        let mut child = Command::new("/proc/self/exe")
            .arg0(format!("{NAME}-watch")) // so control.rs never takes it for the wallpaper
            .args([HELPER, mode])
            .env(NEVER, never) // not an argument: `ps` shows those to all
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let out = child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
        // SAFETY: plain calls on a descriptor we own
        unsafe {
            let flags = libc::fcntl(out.as_raw_fd(), libc::F_GETFL);
            libc::fcntl(out.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        Ok((child, out))
    }

    pub fn ended(&self) -> bool {
        self.child.is_none()
    }

    pub fn read(&mut self) -> Vec<Report> {
        let Some((_, out)) = &mut self.child else { return vec![] };
        // an end of file means the helper is gone; "would block" that it has no more to say
        let ended = !matches!(out.read_to_end(&mut self.buffer), Err(e) if e.kind() == ErrorKind::WouldBlock);
        if ended {
            self.close();
        }
        let Some(end) = self.buffer.iter().rposition(|b| *b == b'\n') else { return vec![] };
        let whole: Vec<u8> = self.buffer.drain(..=end).collect();
        whole.split(|b| *b == b'\n').filter_map(Report::parse).collect()
    }

    pub fn close(&mut self) {
        let Some((mut child, _)) = self.child.take() else { return };
        // SAFETY: a plain call; the child is not reaped yet, so the pid is still its own
        unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
        let deadline = Instant::now() + Duration::from_secs(2);
        while matches!(child.try_wait(), Ok(None)) {
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: u16, detail: u32) -> Vec<u8> {
        let mut e = vec![0u8; 32];
        (e[0], e[1]) = (GENERIC_EVENT, 131);
        e[8..10].copy_from_slice(&kind.to_ne_bytes());
        e[16..20].copy_from_slice(&detail.to_ne_bytes());
        e
    }

    #[test]
    fn keys_count_whatever_they_are_and_the_wheel_does_not() {
        assert_eq!([0, 38, u32::MAX].map(|k| count(&event(13, k), 131)), [(1, 0); 3]);
        assert_eq!([1, 4, 7, 9].map(|b| count(&event(15, b), 131)), [(0, 1), (0, 0), (0, 0), (0, 1)]);
        assert_eq!(count(&event(13, 1), 99), (0, 0));
        assert_eq!(count(&[13; 8], 131), (0, 0));
    }
}
