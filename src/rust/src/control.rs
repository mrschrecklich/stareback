//! The pidfile and the lock that let `--stop` and `--replace` find a running instance. Named
//! after this program (`NAME`).
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::NAME;

pub const STOP_GRACE: f64 = 2.0; // seconds a stopping instance gets before it is killed

pub fn default_pidfile() -> PathBuf {
    // SAFETY: getuid cannot fail
    let uid = unsafe { libc::getuid() };
    let base = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty());
    let base = base.map_or_else(|| PathBuf::from(format!("/tmp/stareback-{uid}")), PathBuf::from);
    base.join(format!("{NAME}.pid"))
}

pub fn write_pidfile(path: &Path) -> std::io::Result<()> {
    std::fs::write(path, format!("{}\n", std::process::id()))
}

fn read_pid(path: &Path) -> Option<i32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok().filter(|p| *p > 0)
}

/// Remove the pidfile only if it still names us, so a newer instance keeps its own.
pub fn remove_pidfile(path: &Path) {
    if read_pid(path) == Some(std::process::id() as i32) {
        let _ = std::fs::remove_file(path);
    }
}

/// Whether `pid` is this program, so a pidfile left behind never makes us signal an unrelated
/// process that reused the number. The watching helper goes by another name (watch.rs).
fn is_ours(pid: i32) -> bool {
    let Ok(argv) = std::fs::read(format!("/proc/{pid}/cmdline")) else { return false };
    names_us(&argv, NAME)
}

/// Whether a command line, its words ended by zeros, is that of the program `name`. Up to 0.2.0 it was
/// a Python script, which an update finds still running: `python3 /usr/bin/stareback`.
fn names_us(argv: &[u8], name: &str) -> bool {
    let file = |word: &[u8]| Path::new(std::ffi::OsStr::from_bytes(word)).file_name().map(|n| n.as_bytes().to_vec());
    let mut words = argv.split(|b| *b == 0);
    let Some(first) = words.next().and_then(file) else { return false };
    let script = || words.next().and_then(file).is_some_and(|n| n == name.as_bytes());
    first == name.as_bytes() || first.starts_with(b"python3") && { script }()
}

/// Take the one-instance lock, an exclusive flock on `path`, waiting up to `wait` seconds. The
/// file holds it until it is dropped; None if another process has it.
pub fn take_lock(path: &Path, wait: f64) -> std::io::Result<Option<File>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path)?;
    let deadline = Instant::now() + Duration::from_secs_f64(wait);
    loop {
        // SAFETY: a plain call on a descriptor we own
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(Some(file));
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != ErrorKind::WouldBlock {
            return Err(e);
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The pid of the running instance the pidfile names, or None (stale pidfiles are removed).
pub fn running_pid(path: &Path) -> Option<i32> {
    let pid = read_pid(path)?;
    if is_ours(pid) {
        return Some(pid);
    }
    let _ = std::fs::remove_file(path);
    None
}

fn wait_gone(pid: i32, wait: f64) -> bool {
    let deadline = Instant::now() + Duration::from_secs_f64(wait);
    while is_ours(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Stop the running instance: SIGTERM, and SIGKILL if it is still there after STOP_GRACE (a hung
/// one would keep the lock). False if none is running.
pub fn stop_running(path: &Path) -> bool {
    let Some(pid) = running_pid(path) else { return false };
    // SAFETY: a plain call; `is_ours` has just checked whose pid this is
    unsafe { libc::kill(pid, libc::SIGTERM) };
    let _ = std::fs::remove_file(path);
    if !wait_gone(pid, STOP_GRACE) {
        // SAFETY: as above; it was still ours a moment ago
        unsafe { libc::kill(pid, libc::SIGKILL) };
        wait_gone(pid, 1.0);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_itself_and_the_python_program_before_it() {
        let ours = |argv: &str| names_us(argv.replace(' ', "\0").as_bytes(), "stareback");
        assert!(ours("stareback --replace") && ours("/usr/bin/stareback") && ours("/usr/bin/python3 /usr/bin/stareback"));
        assert!(!ours("/usr/bin/python3 /usr/bin/stareback-settings") && !ours("stareback-watch --watch-helper"));
        assert!(!ours("vim /usr/bin/stareback") && !ours("") && !ours("stareback-try"));
    }

    #[test]
    fn one_holds_the_lock_and_stale_pidfiles_go() {
        let dir = std::env::temp_dir().join(format!("stareback-control-{}", std::process::id()));
        let lock = dir.join("x.lock");
        let held = take_lock(&lock, 0.0).unwrap().unwrap();
        assert!(take_lock(&lock, 0.0).unwrap().is_none());
        drop(held);
        assert!(take_lock(&lock, 0.0).unwrap().is_some());
        let pid = dir.join("x.pid");
        write_pidfile(&pid).unwrap(); // names this test, which is not the program
        assert!(running_pid(&pid).is_none() && !pid.exists());
        assert!(!stop_running(&pid));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
