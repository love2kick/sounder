//! The metronome: a click on each beat, with an accent on the first beat of a
//! bar. The count-in clicks before the play starts.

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
        if self.enabled {
            self.click(beat);
        }
    }

    /// Start a click for `beat`, also if the metronome is off (the count-in).
    pub(crate) fn click(&mut self, beat: Beat) {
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

/// A count-in: clicks on the beats of some bars while the transport is
/// stopped, then the start of play.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CountIn {
    /// The samples of one beat.
    beat_samples: f64,
    /// The number of beats of the count-in.
    beats: u64,
    /// The beats in one bar.
    beats_per_bar: u64,
    /// The sample since the count-in start.
    sample: u64,
}

impl CountIn {
    /// Make a count-in of `bars` bars of `beats_per_bar` beats of `beat_samples` samples each.
    pub(crate) fn new(bars: u32, beats_per_bar: u32, beat_samples: f64) -> Self {
        Self {
            beat_samples,
            beats: u64::from(bars) * u64::from(beats_per_bar),
            beats_per_bar: u64::from(beats_per_bar).max(1),
            sample: 0,
        }
    }

    /// Give the beats of the count-in that did not start yet, with the beat
    /// that plays now: 3, 2, 1 in the last three beats.
    pub(crate) fn beats_left(&self) -> u32 {
        let started = (self.sample as f64 / self.beat_samples).floor() as u64;
        u32::try_from(self.beats.saturating_sub(started)).unwrap_or(u32::MAX)
    }

    /// Go one sample on. Give the beat that starts at this sample, and tell if
    /// the count-in ended: the play starts at this sample.
    pub(crate) fn step(&mut self) -> (Option<Beat>, bool) {
        let index = (self.sample as f64 / self.beat_samples).floor() as u64;
        let at_beat = (index as f64 * self.beat_samples).round() as u64 == self.sample;
        self.sample += 1;
        if index >= self.beats {
            return (None, at_beat);
        }
        let beat = at_beat.then_some(Beat {
            index,
            is_bar_start: index.is_multiple_of(self.beats_per_bar),
        });
        (beat, false)
    }
}
