//! Real-time priority that a thread takes itself.
//!
//! On Windows and macOS a thread can only change its own priority in the way that
//! audio needs. The audio thread belongs to the driver library, so the UI thread asks, and
//! the next callback does it: one call of the system before the first block, or after a change of
//! the setting, and one relaxed load in each other callback.

use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

/// Nobody asked.
const IDLE: u8 = 0;
/// The UI thread asked.
const ASKED: u8 = 1;
/// The system gave the priority.
const GIVEN: u8 = 2;
/// The system refused the priority.
const REFUSED: u8 = 3;
/// The UI thread has the answer.
const TOLD: u8 = 4;

/// The request of the UI thread and the answer of the audio thread. No lock.
#[derive(Debug, Default)]
pub struct OwnPriority {
    state: AtomicU8,
    /// The error code of the system, for [`REFUSED`].
    code: AtomicU32,
}

impl OwnPriority {
    /// Ask the audio thread to raise its priority, one time for each stream. Gives the
    /// answer once, and `None` at all other times. A refusal has the code of the system.
    ///
    /// Call it from the UI thread, again and again.
    pub fn ask(&self) -> Option<Result<(), u32>> {
        let answer = match self.state.load(Ordering::Acquire) {
            IDLE => {
                self.state.store(ASKED, Ordering::Release);
                return None;
            }
            GIVEN => Ok(()),
            REFUSED => Err(self.code.load(Ordering::Relaxed)),
            _ => return None,
        };
        self.state.store(TOLD, Ordering::Release);
        Some(answer)
    }

    /// Do the request with `raise`, if there is one. The audio thread calls it. It does not
    /// allocate or lock.
    pub fn answer(&self, raise: impl FnOnce() -> Result<(), u32>) {
        if self.state.load(Ordering::Relaxed) != ASKED {
            return;
        }
        let state = match raise() {
            Ok(()) => GIVEN,
            Err(code) => {
                self.code.store(code, Ordering::Relaxed);
                REFUSED
            }
        };
        self.state.store(state, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audio_thread_answers_one_request_once() {
        let priority = OwnPriority::default();
        priority.answer(|| panic!("nobody asked"));
        assert_eq!(priority.ask(), None);
        assert_eq!(priority.ask(), None, "no callback yet");
        assert_no_alloc::assert_no_alloc(|| priority.answer(|| Ok(())));
        priority.answer(|| panic!("only one time"));
        assert_eq!(priority.ask(), Some(Ok(())));
        assert_eq!(priority.ask(), None);
        priority.answer(|| panic!("the stream has its answer"));
    }

    #[test]
    fn a_refusal_has_the_code_of_the_system() {
        let priority = OwnPriority::default();
        priority.ask();
        std::thread::scope(|scope| {
            scope.spawn(|| priority.answer(|| Err(1_552)));
        });
        assert_eq!(priority.ask(), Some(Err(1_552)));
        assert_eq!(priority.ask(), None);
    }
}
