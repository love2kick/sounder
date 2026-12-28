//! The delay lines of the inserts of all voices.

use sounder_dsp::synth2::insert;

use super::VOICES;
use crate::INSERTS;

/// The delay lines: [`INSERTS`] lines for each voice.
pub(super) struct InsertLines {
    samples: Box<[f32]>,
    length: usize,
}

impl InsertLines {
    /// Make the lines for a sample rate in Hz.
    pub(super) fn new(sample_rate: f32) -> Self {
        let length = insert::line_length(sample_rate);
        Self {
            samples: vec![0.0; VOICES * INSERTS * length].into_boxed_slice(),
            length,
        }
    }

    /// The length of one line in samples.
    pub(super) fn length(&self) -> usize {
        self.length
    }

    /// Give the lines of each voice, one part for each voice.
    pub(super) fn voices(&mut self) -> impl Iterator<Item = &mut [f32]> {
        self.samples.chunks_mut(INSERTS * self.length)
    }
}
