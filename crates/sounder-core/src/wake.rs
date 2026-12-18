//! A wake signal from the threads of Sounder to the window.
//!
//! The window draws no frame while nothing moves. A thread that has news for
//! the window (the audio thread, the import thread, the MIDI input) calls
//! [`Wake::wake`]. A watch thread of the window reads [`Wake::count`] a few
//! times a second and asks for a frame when the count changed.
//!
//! The signal is one atomic counter, so the audio thread can use it: a wake
//! does not lock and does not allocate.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A shared counter that asks the window for a new frame.
///
/// Clones share the counter. The default value has its own counter that no
/// one watches, so a wake of an engine without a window does nothing.
#[derive(Debug, Clone, Default)]
pub struct Wake(Arc<AtomicU64>);

impl Wake {
    /// Make a new signal with its own counter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the window for a new frame.
    pub fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// The number of wakes since the start. The watch thread compares it
    /// with the last value it saw.
    pub fn count(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_the_counter() {
        let wake = Wake::new();
        let other = wake.clone();
        assert_eq!(wake.count(), 0);
        other.wake();
        other.wake();
        assert_eq!(wake.count(), 2);
        assert_eq!(Wake::new().count(), 0);
    }
}
