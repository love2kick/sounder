//! The metronome: a click on each beat, with an accent on the first beat of a bar.

use sounder_dsp::ClickVoice;

use crate::transport::Beat;

/// The click frequency on the first beat of a bar, in Hz.
const ACCENT_FREQUENCY: f32 = 1_500.0;

/// The click frequency on the other beats, in Hz.
const BEAT_FREQUENCY: f32 = 1_000.0;

/// The click level on the first beat of a bar, as a linear gain.
const ACCENT_LEVEL: f32 = 0.5;

/// The click level on the other beats, as a linear gain.
const BEAT_LEVEL: f32 = 0.3;

/// The metronome.
pub(crate) struct Metronome {
    enabled: bool,
    voice: ClickVoice,
}

impl Metronome {
    pub(crate) fn new(sample_rate: f32, enabled: bool) -> Self {
        Self {
            enabled,
            voice: ClickVoice::new(sample_rate),
        }
    }

    /// Turn the metronome on or off. A click that plays now plays to its end.
    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Start a click for `beat` if the metronome is on.
    pub(crate) fn on_beat(&mut self, beat: Beat) {
        if !self.enabled {
            return;
        }
        if beat.is_bar_start {
            self.voice.trigger(ACCENT_FREQUENCY, ACCENT_LEVEL);
        } else {
            self.voice.trigger(BEAT_FREQUENCY, BEAT_LEVEL);
        }
    }

    /// Give the next sample of the click sound.
    pub(crate) fn next_sample(&mut self) -> f32 {
        self.voice.next_sample()
    }
}
