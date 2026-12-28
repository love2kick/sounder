//! The thread that looks for new MIDI ports, so the window never waits for the MIDI system.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use sounder_core::wake::Wake;

use super::system::{MidiSystem, PortLists, prepare_scan};

/// The time between two reads of the port lists. On Linux a read is a few calls of the kernel,
/// and a device that comes back at once can get its old number: a short time sees the break.
const SCAN_TIME: Duration =
    Duration::from_millis(if cfg!(target_os = "linux") { 500 } else { 1000 });

/// The time to the next try after an error: the MIDI service does not run.
const ERROR_TIME: Duration = Duration::from_secs(10);

/// Stops the thread at once: it does not sleep to the end.
#[derive(Default)]
struct Stop {
    stopped: AtomicBool,
    lock: Mutex<()>,
    signal: Condvar,
}

/// The thread that reads the port lists. Drop it to stop the thread.
pub struct PortWatch {
    news: Receiver<Result<PortLists, String>>,
    stop: Arc<Stop>,
}

impl PortWatch {
    /// Start the thread. It sends the lists one time at the start, then after each change, and
    /// wakes the window. Gives `None` if the system cannot start a thread.
    pub fn start(system: Arc<dyn MidiSystem>, wake: Wake) -> Option<Self> {
        prepare_scan();
        let (sender, news) = mpsc::channel();
        let stop = Arc::new(Stop::default());
        let watched = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("sounder-midi-ports".into())
            .spawn(move || {
                let mut scan = system.scanner();
                let mut last = None;
                while !watched.stopped.load(Ordering::Relaxed) {
                    let lists = scan();
                    let pause = if lists.is_ok() { SCAN_TIME } else { ERROR_TIME };
                    if last.as_ref() != Some(&lists) {
                        last = Some(lists.clone());
                        if sender.send(lists).is_err() {
                            return;
                        }
                        wake.wake();
                    }
                    let guard = watched.lock.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = watched.signal.wait_timeout(guard, pause);
                }
            })
            .map_err(|error| tracing::warn!(%error, "Cannot start the thread for new MIDI ports"))
            .ok()?;
        Some(Self { news, stop })
    }

    /// Give the newest lists since the last call, or `None` without a change.
    pub fn take(&self) -> Option<Result<PortLists, String>> {
        self.news.try_iter().last()
    }
}

impl Drop for PortWatch {
    fn drop(&mut self) {
        // The thread can wait for the MIDI system: the end of the program does not wait for it.
        self.stop.stopped.store(true, Ordering::Relaxed);
        self.stop.signal.notify_all();
    }
}
