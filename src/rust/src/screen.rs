//! Is the screen locked or blanked? Then nobody sees the background, and it stops drawing.
//!
//! Asks GNOME's screensaver on the session bus. The Python program starts `gdbus` for that every
//! five seconds (7 ms a call); this talks to the bus itself, over one connection that stays open,
//! and is also told at once when the lock comes or goes. Anything unexpected counts as "not
//! blanked", so a desktop without that service just keeps animating.
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};

const SAVER: (&str, &str) = ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver");
const BUS: (&str, &str) = ("org.freedesktop.DBus", "/org/freedesktop/DBus");
const RULE: &str = "type='signal',interface='org.gnome.ScreenSaver',member='ActiveChanged',path='/org/gnome/ScreenSaver'";
// kinds of messages
const CALL: u8 = 1;
const REPLY: u8 = 2;
const ERROR: u8 = 3;
const SIGNAL: u8 = 4;
const MOST: usize = 1 << 20; // a longer message is not one we asked for

fn align(buf: &mut Vec<u8>, n: usize) {
    buf.resize(buf.len().next_multiple_of(n), 0);
}

fn put_text(buf: &mut Vec<u8>, text: &str) {
    align(buf, 4);
    buf.extend((text.len() as u32).to_le_bytes());
    buf.extend(text.as_bytes());
    buf.push(0);
}

/// A method call in the bus's wire format, with at most one text as its argument.
fn call(serial: u32, (service, path): (&str, &str), method: &str, argument: Option<&str>) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(text) = argument {
        put_text(&mut body, text);
    }
    // flag 2: do not start the service for this
    let mut m = vec![b'l', CALL, 2, 1];
    m.extend((body.len() as u32).to_le_bytes());
    m.extend(serial.to_le_bytes());
    m.extend([0; 4]); // the length of the fields, below
    // where the service's name is also its interface's
    for (code, kind, text) in [(1, b'o', path), (2, b's', service), (3, b's', method), (6, b's', service)] {
        align(&mut m, 8);
        m.extend([code, 1, kind, 0]);
        put_text(&mut m, text);
    }
    if argument.is_some() {
        align(&mut m, 8);
        m.extend([8, 1, b'g', 0, 1, b's', 0]);
    }
    let fields = m.len() as u32 - 16;
    m[12..16].copy_from_slice(&fields.to_le_bytes());
    align(&mut m, 8);
    m.extend(body);
    m
}

/// What of a message matters here.
#[derive(Debug, PartialEq)]
struct Message {
    kind: u8,
    reply_to: u32,
    member: String,
    yes: bool, // its body starts with a true
}

/// The first message in `buf` and its length; None: not all of it is there; Err: it is broken.
fn parse(buf: &[u8]) -> Result<Option<(Message, usize)>, ()> {
    let number = |at: usize| -> Option<u32> { Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?)) };
    if buf.len() < 16 {
        return Ok(None);
    }
    if buf[0] != b'l' {
        return Err(()); // the other byte order: no bus on this PC writes that
    }
    let (body, fields) = (number(4).ok_or(())? as usize, number(12).ok_or(())? as usize);
    if body > MOST || fields > MOST {
        return Err(());
    }
    let start = (16 + fields).next_multiple_of(8);
    if buf.len() < start + body {
        return Ok(None);
    }
    let mut m = Message { kind: buf[1], reply_to: 0, member: String::new(), yes: false };
    m.yes = body >= 4 && number(start) == Some(1);
    let mut at = 16;
    while at < 16 + fields {
        at = at.next_multiple_of(8);
        let [code, 1, kind, 0] = *buf.get(at..at + 4).ok_or(())? else { break };
        at += 4;
        match kind {
            b'u' => {
                if code == 5 {
                    m.reply_to = number(at).ok_or(())?;
                }
                at += 4;
            }
            b's' | b'o' => {
                let n = number(at).ok_or(())? as usize;
                let text = buf.get(at + 4..at + 4 + n).ok_or(())?;
                if code == 3 {
                    m.member = String::from_utf8_lossy(text).into_owned();
                }
                at += 4 + n + 1;
            }
            b'g' => at += *buf.get(at).ok_or(())? as usize + 2,
            _ => break,
        }
    }
    Ok(Some((m, start + body)))
}

fn connect(address: &str) -> Option<UnixStream> {
    address.split(';').find_map(|one| {
        let keys = one.strip_prefix("unix:")?;
        let get = |k: &str| keys.split(',').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('='));
        let stream = match (get("path"), get("abstract")) {
            (Some(path), _) => UnixStream::connect(path).ok()?,
            (_, Some(name)) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(name).ok()?).ok()?,
            _ => return None,
        };
        stream.set_nonblocking(true).ok()?;
        Some(stream)
    })
}

/// The screensaver, as far as this program cares.
pub struct Saver {
    address: String,
    stream: Option<UnixStream>,
    greeted: bool, // the bus has answered our login line
    buf: Vec<u8>,
    serial: u32,
    asked: u32, // the serial of the last question
    pub active: bool,
}

impl Saver {
    /// `address` as in DBUS_SESSION_BUS_ADDRESS.
    pub fn new(address: String) -> Saver {
        Saver { address, stream: None, greeted: false, buf: vec![], serial: 0, asked: 0, active: false }
    }

    pub fn fd(&self) -> i32 {
        self.stream.as_ref().map_or(-1, |s| s.as_raw_fd())
    }

    /// Ask whether the screen is blanked; `read` takes the answer when it comes. Connects first
    /// if need be.
    pub fn ask(&mut self) {
        let mut out = Vec::new();
        if self.stream.is_none() {
            self.stream = connect(&self.address);
            (self.greeted, self.serial) = (false, 0);
            self.buf.clear();
            // SAFETY: getuid cannot fail
            let uid = unsafe { libc::getuid() }.to_string();
            let uid: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
            out.extend(format!("\0AUTH EXTERNAL {uid}\r\nBEGIN\r\n").bytes());
            out.extend(self.next(BUS, "Hello", None));
            out.extend(self.next(BUS, "AddMatch", Some(RULE)));
        }
        out.extend(self.next(SAVER, "GetActive", None));
        self.asked = self.serial;
        // a few hundred bytes always fit into a fresh socket; if not, the bus is stuck
        let sent = self.stream.as_mut().map(|s| s.write(&out));
        if !matches!(sent, Some(Ok(n)) if n == out.len()) {
            self.drop_bus();
        }
    }

    fn next(&mut self, to: (&str, &str), method: &str, argument: Option<&str>) -> Vec<u8> {
        self.serial += 1;
        call(self.serial, to, method, argument)
    }

    fn drop_bus(&mut self) {
        self.stream = None;
        self.active = false;
    }

    /// Take what the bus has sent. Never waits.
    pub fn read(&mut self) {
        let Some(stream) = &mut self.stream else { return };
        let done = stream.read_to_end(&mut self.buf);
        let open = matches!(done, Err(e) if e.kind() == ErrorKind::WouldBlock);
        if !open || !self.understand() || self.buf.len() > MOST {
            self.drop_bus();
        }
    }

    fn understand(&mut self) -> bool {
        if !self.greeted {
            let Some(end) = self.buf.windows(2).position(|w| w == b"\r\n") else { return true };
            if !self.buf.starts_with(b"OK ") {
                return false;
            }
            self.buf.drain(..end + 2);
            self.greeted = true;
        }
        loop {
            let (m, n) = match parse(&self.buf) {
                Ok(Some(found)) => found,
                Ok(None) => return true,
                Err(()) => return false,
            };
            self.buf.drain(..n);
            match m.kind {
                REPLY | ERROR if m.reply_to == self.asked => self.active = m.kind == REPLY && m.yes,
                SIGNAL if m.member == "ActiveChanged" => self.active = m.yes,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn answer(kind: u8, reply_to: u32, member: &str, yes: Option<bool>) -> Vec<u8> {
        let mut m = vec![b'l', kind, 0, 1];
        m.extend((yes.map_or(0u32, |_| 4)).to_le_bytes());
        m.extend(9u32.to_le_bytes());
        m.extend([0; 4]);
        m.extend([8, 1, b'g', 0, 1, b'b', 0, 0]);
        m.extend([5, 1, b'u', 0]);
        m.extend(reply_to.to_le_bytes());
        if !member.is_empty() {
            m.extend([3, 1, b's', 0]);
            put_text(&mut m, member);
        }
        let n = m.len() as u32 - 16;
        m[12..16].copy_from_slice(&n.to_le_bytes());
        align(&mut m, 8);
        m.extend(yes.map_or(vec![], |y| (y as u32).to_le_bytes().to_vec()));
        m
    }

    #[test]
    fn a_bus_is_asked_and_listened_to() {
        let path = std::env::temp_dir().join(format!("stareback-bus-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let bus = UnixListener::bind(&path).unwrap();
        let mut s = Saver::new(format!("tcp:host=x;unix:path={},guid=1", path.display()));
        s.ask();
        let (mut end, _) = bus.accept().unwrap();
        let mut got = vec![0; 4096];
        let n = end.read(&mut got).unwrap();
        got.truncate(n);
        let login = got.windows(7).position(|w| w == b"BEGIN\r\n").unwrap() + 7;
        assert!(got.starts_with(b"\0AUTH EXTERNAL 3"));
        let mut rest = &got[login..];
        let mut members = Vec::new();
        while let Some((m, n)) = parse(rest).unwrap() {
            members.push(m.member);
            rest = &rest[n..];
        }
        assert!(rest.is_empty());
        assert_eq!(members, ["Hello", "AddMatch", "GetActive"]);

        end.write_all(b"OK 1234\r\n").unwrap();
        let yes = answer(REPLY, 3, "", Some(true));
        end.write_all(&yes[..20]).unwrap(); // in two pieces
        s.read();
        assert!(!s.active);
        end.write_all(&yes[20..]).unwrap();
        s.read();
        assert!(s.active);
        end.write_all(&answer(SIGNAL, 0, "ActiveChanged", Some(false))).unwrap();
        s.read();
        assert!(!s.active);
        end.write_all(&answer(SIGNAL, 0, "ActiveChanged", Some(true))).unwrap();
        s.read();
        s.ask();
        end.write_all(&answer(ERROR, 4, "", None)).unwrap(); // the service is gone
        s.read();
        assert!(!s.active && s.fd() >= 0);
        drop(end);
        let mut tries = 400;
        // another test's child may hold a copy of that end until it runs its program
        while s.fd() >= 0 && tries > 0 {
            tries -= 1;
            s.read();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(s.fd() < 0);
        std::fs::remove_file(path).unwrap();
        s.ask(); // nobody there
        assert!(s.fd() < 0 && !s.active);
    }

    #[test]
    fn broken_messages_are_refused_not_believed() {
        let good = answer(REPLY, 3, "x", Some(true));
        for n in 0..good.len() {
            assert_eq!(parse(&good[..n]), Ok(None));
        }
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0xff;
            let _ = parse(&bad); // must not panic
        }
    }
}
