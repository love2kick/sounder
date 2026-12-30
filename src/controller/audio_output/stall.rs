//! The watch over the audio thread: it finds an output that stopped without an error.
//!
//! The audio library waits for the sound server without a time limit. After an underrun the
//! server can miss the call that wakes the audio thread. The library gives no error then, and
//! the playback stands still for ever. The controller looks at the blocks of the audio thread in
//! each tick and opens the output again.

use std::time::{Duration, Instant};

use sounder_io::audio::Pulse;

/// The time without a new block after which the output counts as stopped. The largest usual
/// block is shorter than 0.2 s.
const LIMIT: Duration = Duration::from_secs(1);

/// The most time that one look adds. After a long stop of the full program the audio thread
/// thus gets time to go on.
const LONGEST_LOOK: Duration = Duration::from_millis(250);

/// What the watch found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stall {
    /// The audio thread waits for the sound server, or it ended. A new output helps.
    Silent,
    /// The audio thread is in the engine and does not come back. The output cannot close.
    Busy,
}

/// The watch over the output that runs. Make a new one for each output.
#[derive(Debug, Default)]
pub(super) struct StallWatch {
    /// The blocks at the last look.
    blocks: u64,
    last_look: Option<Instant>,
    /// The time without a new block.
    waited: Duration,
    /// Tells if this stall is reported.
    reported: bool,
}

impl StallWatch {
    /// Look at the audio thread at the time `now`. Give a stall one time.
    ///
    /// An output that did not play its first block yet is not a stall: the device can need time.
    pub(super) fn look(&mut self, pulse: Pulse, now: Instant) -> Option<Stall> {
        let last = self.last_look.replace(now).unwrap_or(now);
        if pulse.blocks != self.blocks {
            self.blocks = pulse.blocks;
            self.waited = Duration::ZERO;
            self.reported = false;
        } else if pulse.blocks > 0 {
            self.waited += now.duration_since(last).min(LONGEST_LOOK);
        }
        if self.waited < LIMIT || self.reported {
            return None;
        }
        self.reported = true;
        Some(if pulse.inside {
            Stall::Busy
        } else {
            Stall::Silent
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Look each 100 ms at an audio thread that stands still. Give the look that finds a stall.
    fn find(watch: &mut StallWatch, pulse: Pulse, from: Instant) -> Option<(u32, Stall)> {
        (0..100).find_map(|n| {
            let found = watch.look(pulse, from + Duration::from_millis(100) * n);
            found.map(|stall| (n, stall))
        })
    }

    #[test]
    fn a_silent_audio_thread_is_found_one_time_after_the_limit() {
        for (inside, stall) in [(false, Stall::Silent), (true, Stall::Busy)] {
            let mut watch = StallWatch::default();
            let start = Instant::now();
            let pulse = Pulse { blocks: 7, inside };
            assert_eq!(find(&mut watch, pulse, start), Some((10, stall)));
            let later = start + Duration::from_secs(2);
            assert_eq!(find(&mut watch, pulse, later), None, "reported one time");
            // It plays again and stops again: a new report.
            let pulse = Pulse { blocks: 8, inside };
            let later = start + Duration::from_secs(20);
            assert_eq!(find(&mut watch, pulse, later), Some((10, stall)));
        }
    }

    #[test]
    fn an_output_that_plays_or_did_not_start_is_no_stall() {
        let start = Instant::now();
        let mut watch = StallWatch::default();
        for n in 0..100 {
            let pulse = Pulse {
                blocks: n / 5,
                inside: false,
            };
            let now = start + Duration::from_millis(100) * n as u32;
            assert_eq!(watch.look(pulse, now), None, "look {n}");
        }
        let mut watch = StallWatch::default();
        assert_eq!(find(&mut watch, Pulse::default(), start), None);
    }

    #[test]
    fn a_long_stop_of_the_program_is_no_stall() {
        let start = Instant::now();
        let mut watch = StallWatch::default();
        let pulse = Pulse {
            blocks: 3,
            inside: false,
        };
        assert_eq!(watch.look(pulse, start), None);
        assert_eq!(watch.look(pulse, start + Duration::from_secs(60)), None);
    }
}
