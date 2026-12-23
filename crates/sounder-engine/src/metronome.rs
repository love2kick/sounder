//! The metronome: a click on each beat, with an accent on the first beat of a
//! bar. The count-in clicks before the play starts.

use sounder_core::time::TimeSignature;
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
    /// The ticks of one beat.
    beat_ticks: f64,
    /// The number of beats of the count-in.
    beats: u64,
    /// The beats in one bar.
    beats_per_bar: u64,
    /// The sample since the count-in start.
    sample: u64,
}

impl CountIn {
    /// Make a count-in of `bars` bars. A tick has `samples_per_tick` samples.
    pub(crate) fn new(bars: u32, signature: TimeSignature, samples_per_tick: f64) -> Self {
        let beat_ticks = f64::from(signature.ticks_per_beat());
        let beats_per_bar = u64::from(signature.ticks_per_bar() / signature.ticks_per_beat());
        Self {
            beat_samples: beat_ticks * samples_per_tick,
            beat_ticks,
            beats: u64::from(bars) * beats_per_bar,
            beats_per_bar: beats_per_bar.max(1),
            sample: 0,
        }
    }

    /// Give the beat at a sample. A beat starts at the sample next to its exact
    /// time: at most tempos this time is between two samples.
    fn beat_at(&self, sample: u64) -> u64 {
        ((sample as f64 + 0.5) / self.beat_samples).floor() as u64
    }

    /// Give the beats of the count-in that did not start yet, with the beat
    /// that plays now: 3, 2, 1 in the last three beats.
    pub(crate) fn beats_left(&self) -> u32 {
        let started = self.beat_at(self.sample);
        u32::try_from(self.beats.saturating_sub(started)).unwrap_or(u32::MAX)
    }

    /// Give the ticks until the play starts and the ticks of one sample.
    pub(crate) fn ticks_left(&self) -> (f64, f64) {
        let samples = (self.beats as f64 * self.beat_samples - self.sample as f64).max(0.0);
        let step = self.beat_ticks / self.beat_samples;
        (samples * step, step)
    }

    /// Go one sample on. Give the beat that starts at this sample, and tell if
    /// the count-in ended: the play starts at this sample.
    pub(crate) fn step(&mut self) -> (Option<Beat>, bool) {
        let index = self.beat_at(self.sample);
        let at_beat = self.sample == 0 || self.beat_at(self.sample - 1) < index;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The count-in ends at each tempo, next to the exact time, with all its clicks.
    /// Before phase 140 it never ended at 165 or 180 BPM: the last beat was between two samples.
    #[test]
    fn a_count_in_ends_at_each_tempo() {
        let signature = TimeSignature::new(4, 4).unwrap();
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for tenth in (600..=3000).step_by(7).chain([1650, 1800]) {
                let tempo = f64::from(tenth) / 10.0;
                let ticks = f64::from(signature.ticks_per_beat());
                let samples_per_tick = 60.0 / tempo * rate / ticks;
                let mut count_in = CountIn::new(1, signature, samples_per_tick);
                let end = 4.0 * 60.0 / tempo * rate;
                let (mut clicks, mut sample) = (0, 0_u32);
                loop {
                    let (beat, done) = count_in.step();
                    clicks += u32::from(beat.is_some());
                    if done {
                        break;
                    }
                    sample += 1;
                    assert!(f64::from(sample) < end + 2.0, "{tempo} BPM at {rate} Hz");
                }
                assert_eq!(clicks, 4, "{tempo} BPM at {rate} Hz");
                assert!((f64::from(sample) - end).abs() <= 0.5 + 1e-6, "{tempo} BPM");
            }
        }
    }
}
