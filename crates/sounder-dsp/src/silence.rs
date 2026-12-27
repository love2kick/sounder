//! The skip of silence: silent tracks do nearly no work while the song plays.
//!
//! A device or an instrument without a voice and without a tail does not run
//! its frame loop: [`Device::skip_silence`](crate::Device::skip_silence) and
//! [`Instrument::skip_silence_frames`](crate::Instrument::skip_silence_frames)
//! move only the parts that run on (LFO phases, envelopes, ramps). The sound
//! is the same, bit for bit, as with the loop. [`set_skips`] turns the skip
//! off, so a test can compare both.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::Device;

/// Tells if the program skips silence.
static SKIPS: AtomicBool = AtomicBool::new(true);

/// The level below which a sample and a filter state count as silence
/// (-600 dB): it cannot change a sample of a sound. With flush-to-zero, some
/// filters never reach 0. They end in a cycle of the smallest numbers (1e-38).
const TINY: f32 = 1e-30;

/// Tell if a sample or a state is silence (below -600 dB).
#[inline]
pub fn is_silent(x: f32) -> bool {
    x.abs() < TINY
}

/// Tell if silent devices and instruments skip their frame loop.
pub fn skips() -> bool {
    SKIPS.load(Ordering::Relaxed)
}

/// Turn the skip of silence on or off for the whole process. It is on at the
/// start. Only tests and measurements turn it off: the sound is the same.
pub fn set_skips(on: bool) {
    SKIPS.store(on, Ordering::Relaxed);
}

/// Tell if all frames are silence. A sound ends the test at its first frame.
pub fn is_silence(frames: &[(f32, f32)]) -> bool {
    frames.iter().all(|f| is_silent(f.0) && is_silent(f.1))
}

/// Process a block of an effect in place, or skip it if the block is
/// silence and the effect has no tail. The result is the same.
pub fn process_or_skip(effect: &mut impl Device, left: &mut [f32], right: &mut [f32]) {
    let silent = skips() && left.iter().chain(right.iter()).all(|&x| is_silent(x));
    if !silent || !effect.skip_silence(left.len()) {
        effect.process_block(left, right);
    }
}

#[cfg(test)]
mod tests;
