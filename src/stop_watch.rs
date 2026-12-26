//! The end of Sounder at the word of the system: a stop signal, the end of the session
//! or a closed terminal.
//!
//! The system gives a program only a short time then. The watch wakes the main thread, which
//! writes the autosave of unsaved changes and stops without a question. The next start
//! offers the autosave.
//!
//! - Unix: `SIGTERM`, and `SIGHUP` of a closed terminal. After the signal, the program has
//!   the time that it needs.
//! - Windows: the end of the session and a closed console (see the module `windows`). The
//!   system ends the program when the watch returns, thus the watch waits for the main
//!   thread.
//! - The end of the session on macOS, and "Quit" in its menu, end the event loop without a
//!   signal: the exit of the window writes the autosave.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

#[cfg(windows)]
mod windows;

/// The longest wait for the autosave. The system has its own limit (Windows: 5 seconds),
/// which ends the program earlier.
#[cfg(any(windows, test))]
const SAVE_TIME: Duration = Duration::from_secs(20);

/// The longest wait for the rest of the stop after the autosave.
#[cfg(any(windows, test))]
const STOP_TIME: Duration = Duration::from_secs(2);

/// How far the main thread is with the stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// No stop, or the autosave is not complete.
    Running,
    /// The autosave is complete.
    Saved,
    /// The settings are complete too, and the files are closed.
    Stopped,
}

/// The request of the system and the answer of the main thread.
struct Stop {
    requested: AtomicBool,
    stage: Mutex<Stage>,
    changed: Condvar,
}

/// The stop of this process.
static STOP: Stop = Stop::new();

impl Stop {
    const fn new() -> Self {
        Self {
            requested: AtomicBool::new(false),
            stage: Mutex::new(Stage::Running),
            changed: Condvar::new(),
        }
    }

    /// Ask the main thread to stop. Only an atomic write: safe in a signal handler.
    fn request(&self) {
        self.requested.store(true, Ordering::SeqCst);
    }

    /// Give the request once.
    fn take_request(&self) -> bool {
        self.requested.swap(false, Ordering::SeqCst)
    }

    fn reach(&self, stage: Stage) {
        *self.stage.lock().unwrap_or_else(PoisonError::into_inner) = stage;
        self.changed.notify_all();
    }

    /// Wait until the main thread reaches `stage`. Gives `false` after `limit`.
    #[cfg(any(windows, test))]
    fn wait_for(&self, stage: Stage, limit: Duration) -> bool {
        let now = self.stage.lock().unwrap_or_else(PoisonError::into_inner);
        let (now, _) = self
            .changed
            .wait_timeout_while(now, limit, |now| *now < stage)
            .unwrap_or_else(PoisonError::into_inner);
        *now >= stage
    }

    /// Ask for the stop and wait until the main thread is done.
    #[cfg(any(windows, test))]
    fn hold(&self, wake: &dyn Fn(), save_time: Duration, stop_time: Duration) {
        self.request();
        wake();
        if self.wait_for(Stage::Saved, save_time) {
            self.wait_for(Stage::Stopped, stop_time);
        }
    }
}

/// Tell once that the system asks for the stop.
pub fn take_request() -> bool {
    STOP.take_request()
}

/// Tell the watch how far the stop is.
pub fn reach(stage: Stage) {
    STOP.reach(stage);
}

/// Wait at most `limit` for a request, and give it once.
///
/// A closed terminal ends the console input and sends its signal at nearly the same time.
pub fn take_request_within(limit: Duration) -> bool {
    let start = std::time::Instant::now();
    loop {
        if take_request() {
            return true;
        }
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Watch for the end. `wake` wakes the main thread: a window that draws no frames
/// does not see the request by itself. Call it once.
#[cfg(windows)]
pub fn start(wake: impl Fn() + Send + Sync + 'static) {
    windows::start(Box::new(wake));
}

/// Watch for the end. `wake` wakes the main thread: a window that draws no frames
/// does not see the request by itself. Call it once.
#[cfg(unix)]
pub fn start(wake: impl Fn() + Send + Sync + 'static) {
    /// Tells the thread below that a signal came. The main thread takes the request.
    static SIGNAL: AtomicBool = AtomicBool::new(false);
    extern "C" fn on_signal(signal: libc::c_int) {
        if signal == libc::SIGHUP {
            for output in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
                leave_closed_terminal(output);
            }
        }
        STOP.request();
        SIGNAL.store(true, Ordering::SeqCst);
    }
    let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for signal in [libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores into atomics and calls functions that are safe in
        // a signal handler.
        let before = unsafe { libc::signal(signal, handler) };
        if signal == libc::SIGHUP && before == libc::SIG_IGN {
            // `nohup` started Sounder: it must live longer than its terminal.
            // SAFETY: `SIG_IGN` is a valid handler.
            unsafe { libc::signal(signal, libc::SIG_IGN) };
        }
    }
    let spawned = std::thread::Builder::new()
        .name("sounder-stop".into())
        .spawn(move || {
            while !SIGNAL.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(200));
            }
            wake();
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "No watch for the stop signals");
    }
}

/// Send the output `output` to `/dev/null` if it is a terminal. Pipes and files stay.
///
/// A write to a closed terminal fails, and the log then stops the program with a panic in
/// the middle of its stop. Only calls that are safe in a signal handler.
#[cfg(unix)]
fn leave_closed_terminal(output: libc::c_int) {
    // SAFETY: calls with numbers, a constant text, and a structure that is valid to write
    // into. Zero is a correct value for the structure.
    unsafe {
        let mut settings: libc::termios = std::mem::zeroed();
        let terminal = libc::tcgetattr(output, &mut settings) == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EIO);
        if !terminal {
            return;
        }
        let nowhere = libc::open(c"/dev/null".as_ptr(), libc::O_WRONLY);
        if nowhere >= 0 {
            libc::dup2(nowhere, output);
            libc::close(nowhere);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;

    #[cfg(unix)]
    #[test]
    fn a_text_for_a_closed_terminal_goes_nowhere() {
        use std::io::{Read, Write};
        use std::os::fd::{AsRawFd, FromRawFd};
        let (mut main, mut terminal) = (0, 0);
        let none = std::ptr::null_mut();
        // SAFETY: both numbers are valid to write into. The other arguments are optional.
        let made =
            unsafe { libc::openpty(&mut main, &mut terminal, none, none.cast(), none.cast()) };
        assert_eq!(made, 0);
        // SAFETY: the two descriptors are open and belong to nobody else.
        let (main, mut terminal) = unsafe {
            (
                std::fs::File::from_raw_fd(main),
                std::fs::File::from_raw_fd(terminal),
            )
        };
        drop(main);
        assert!(terminal.write_all(b"text").is_err());
        leave_closed_terminal(terminal.as_raw_fd());
        terminal.write_all(b"text").unwrap();

        let (mut reader, mut writer) = std::io::pipe().unwrap();
        leave_closed_terminal(writer.as_raw_fd());
        writer.write_all(b"kept").unwrap();
        drop(writer);
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        assert_eq!(text, "kept");
    }

    #[test]
    fn a_request_comes_once() {
        let stop = Stop::new();
        assert!(!stop.take_request());
        stop.request();
        assert!(stop.take_request());
        assert!(!stop.take_request());
    }

    #[test]
    fn the_watch_waits_for_the_autosave_and_the_stop() {
        let stop = Arc::new(Stop::new());
        let (wake, woken) = std::sync::mpsc::channel();
        let main = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            woken.recv().unwrap();
            assert!(main.take_request());
            main.reach(Stage::Saved);
            std::thread::sleep(Duration::from_millis(50));
            main.reach(Stage::Stopped);
        });
        stop.hold(&|| wake.send(()).unwrap(), SAVE_TIME, STOP_TIME);
        assert!(stop.wait_for(Stage::Stopped, Duration::ZERO));
        thread.join().unwrap();
    }

    #[test]
    fn a_main_thread_that_hangs_does_not_hold_the_system() {
        let stop = Stop::new();
        let start = Instant::now();
        let short = Duration::from_millis(30);
        stop.hold(&|| {}, short, SAVE_TIME);
        assert!(start.elapsed() < Duration::from_secs(10));
        // The autosave is complete, but the window does not close.
        stop.reach(Stage::Saved);
        stop.hold(&|| {}, SAVE_TIME, short);
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
