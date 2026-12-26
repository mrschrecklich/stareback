//! Sleeping until a time on the monotonic clock, or until something has to be done: a message
//! from the X server or the session bus, a finished thread, a signal.
//!
//! `ppoll` counts on the monotonic clock, so a wall clock that is set back (it froze the first
//! version of the Python program for an hour) changes nothing here.
use std::io::Error;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crate::schedule::mono;

static WRITE_END: AtomicI32 = AtomicI32::new(-1);
static STOPPED: AtomicBool = AtomicBool::new(false);

/// SIGTERM or SIGINT has come.
pub fn stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

/// Wake the loop from another thread or a signal.
pub fn nudge() {
    let fd = WRITE_END.load(Ordering::Relaxed);
    if fd >= 0 {
        // SAFETY: write is safe in a signal handler; a full pipe means a nudge is waiting already
        unsafe { libc::write(fd, [0u8].as_ptr().cast(), 1) };
    }
}

extern "C" fn on_signal(_: libc::c_int) {
    STOPPED.store(true, Ordering::Relaxed);
    nudge();
}

pub struct Waker {
    read_end: i32,
}

impl Waker {
    /// Takes over SIGTERM and SIGINT. One a program.
    pub fn new() -> Result<Waker, Error> {
        let mut ends = [0; 2];
        // SAFETY: `ends` has room for two descriptors; the handler only does what a handler may
        unsafe {
            if libc::pipe2(ends.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) != 0 {
                return Err(Error::last_os_error());
            }
            WRITE_END.store(ends[1], Ordering::Relaxed);
            for signal in [libc::SIGTERM, libc::SIGINT] {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as usize;
                action.sa_flags = libc::SA_RESTART;
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
        Ok(Waker { read_end: ends[0] })
    }

    /// Sleep until `at` on the monotonic clock, or until one of `fds` has something to read or a
    /// nudge comes. Negative descriptors are left out.
    pub fn wait(&self, at: f64, fds: &[i32]) {
        let poll = |&fd: &i32| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let mut all: Vec<libc::pollfd> = std::iter::once(&self.read_end).chain(fds).map(poll).collect();
        let left = (at - mono()).clamp(0.0, 3600.0);
        let time = libc::timespec { tv_sec: left as i64, tv_nsec: (left.fract() * 1e9) as i64 };
        // SAFETY: `all` and `time` live across the call; the buffer is as long as it says
        unsafe {
            libc::ppoll(all.as_mut_ptr(), all.len() as libc::nfds_t, &time, std::ptr::null());
            if all[0].revents != 0 {
                let mut buf = [0u8; 64];
                while libc::read(self.read_end, buf.as_mut_ptr().cast(), buf.len()) > 0 {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_wakes_on_time_on_a_nudge_and_on_a_signal() {
        let w = Waker::new().unwrap();
        let t = mono();
        w.wait(t + 0.05, &[-1]);
        assert!((0.05..0.5).contains(&(mono() - t)));
        std::thread::spawn(nudge);
        w.wait(mono() + 30.0, &[]);
        assert!(mono() - t < 10.0 && !stopped());
        // SAFETY: the handler above is in place
        unsafe { libc::raise(libc::SIGTERM) };
        w.wait(mono() + 30.0, &[]);
        assert!(mono() - t < 10.0 && stopped());
    }
}
