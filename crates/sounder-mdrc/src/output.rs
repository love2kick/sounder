//! The way from the three voices to the output of the chip.
//!
//! This is a plain sum. Phase 243 puts the filter, the volume and the output filter of the
//! computer here: at this place each voice still has its own samples, at a quarter of the clock.

use crate::chip::{CHUNK, VOICES};

/// The level of one voice, so that three full voices stay in -1 to 1.
const VOICE_GAIN: f32 = 1.0 / VOICES as f32;

/// Write the sum of the voices.
pub(crate) fn mix(voices: &[[f32; CHUNK]; VOICES], out: &mut [f32]) {
    let [first, second, third] = voices;
    for (((out, a), b), c) in out.iter_mut().zip(first).zip(second).zip(third) {
        *out = (a + b + c) * VOICE_GAIN;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_full_voices_give_full_level() {
        let mut out = [0.0; CHUNK];
        mix(&[[1.0; CHUNK]; VOICES], &mut out);
        assert!(out.iter().all(|x| (x - 1.0).abs() < 1e-6));
        mix(&[[1.0; CHUNK], [-1.0; CHUNK], [0.5; CHUNK]], &mut out);
        assert!(out.iter().all(|x| (x - 0.5 / 3.0).abs() < 1e-6));
    }
}
