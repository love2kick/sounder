//! The watch thread that wakes the window.
//!
//! While nothing moves, the window draws no frame of its own (see
//! [`super::frame_time`]). The engine and the MIDI input count their news in
//! a [`Wake`] signal. This thread reads the count [`POLLS_PER_SECOND`] times a
//! second and asks egui for a frame when it changed. So the window reacts to
//! a note, a meter or a recording within one poll, and an idle window costs
//! no frames. The poll rate is also the highest frame rate that the wakes
//! give.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use eframe::egui;
use sounder_core::wake::Wake;

/// The reads of the wake count in each second.
const POLLS_PER_SECOND: u64 = 15;

/// The watch thread of a window. Drop stops the thread.
pub struct WakeWatch {
    stop: Arc<AtomicBool>,
}

impl WakeWatch {
    /// Start a thread that asks `ctx` for a frame after each change of `wake`.
    /// Gives `None` if the system cannot start the thread: then the window
    /// still draws its slow idle frames.
    pub fn start(ctx: egui::Context, wake: Wake) -> Option<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("sounder-wake".into())
            .spawn(move || {
                let mut last = wake.count();
                while !stopped.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1000 / POLLS_PER_SECOND));
                    let count = wake.count();
                    if count != last {
                        last = count;
                        ctx.request_repaint();
                    }
                }
            })
            .map_err(|error| tracing::warn!(%error, "Cannot start the wake thread"))
            .ok()?;
        Some(Self { stop })
    }
}

impl Drop for WakeWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_wake_asks_the_window_for_a_frame() {
        let ctx = egui::Context::default();
        let repaints = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&repaints);
        ctx.set_request_repaint_callback(move |_| {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        let wake = Wake::new();
        let watch = WakeWatch::start(ctx, wake.clone()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(repaints.load(Ordering::Relaxed), 0, "no wake, no frame");
        wake.wake();
        let start = Instant::now();
        while repaints.load(Ordering::Relaxed) == 0 && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(repaints.load(Ordering::Relaxed) > 0, "a wake gives a frame");
        drop(watch);
    }
}
