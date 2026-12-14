//! Musical time: ticks, tempo, time signature and the conversion to samples.
//!
//! The engine counts time in samples. The musical time unit is the tick:
//! [`TICKS_PER_QUARTER`] ticks for each quarter note. [`TempoMap`] converts
//! ticks to samples and samples to ticks.

use std::fmt;

/// The number of ticks in one quarter note.
pub const TICKS_PER_QUARTER: u32 = 960;

/// The lowest tempo in beats per minute.
pub const MIN_TEMPO: f64 = 20.0;

/// The highest tempo in beats per minute.
pub const MAX_TEMPO: f64 = 999.0;

/// The default tempo in beats per minute.
pub const DEFAULT_TEMPO: f64 = 120.0;

/// A time signature, for example 4/4 or 6/8.
///
/// The beat is the note value of the denominator. In 6/8, a bar has six
/// beats and each beat is an eighth note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeSignature {
    numerator: u8,
    denominator: u8,
}

impl TimeSignature {
    /// The largest numerator.
    pub const MAX_NUMERATOR: u8 = 32;

    /// The largest denominator.
    pub const MAX_DENOMINATOR: u8 = 32;

    /// Make a time signature.
    ///
    /// Gives `None` if the numerator is not 1 to 32, or if the denominator is
    /// not a power of two from 1 to 32.
    pub fn new(numerator: u8, denominator: u8) -> Option<Self> {
        let numerator_ok = (1..=Self::MAX_NUMERATOR).contains(&numerator);
        let denominator_ok = denominator.is_power_of_two() && denominator <= Self::MAX_DENOMINATOR;
        (numerator_ok && denominator_ok).then_some(Self {
            numerator,
            denominator,
        })
    }

    /// The number of beats in one bar.
    pub fn numerator(self) -> u8 {
        self.numerator
    }

    /// The note value of one beat: 4 is a quarter note, 8 is an eighth note.
    pub fn denominator(self) -> u8 {
        self.denominator
    }

    /// Give the length of one beat in ticks.
    pub fn ticks_per_beat(self) -> u32 {
        TICKS_PER_QUARTER * 4 / u32::from(self.denominator)
    }

    /// Give the length of one bar in ticks.
    pub fn ticks_per_bar(self) -> u32 {
        self.ticks_per_beat() * u32::from(self.numerator)
    }
}

impl Default for TimeSignature {
    fn default() -> Self {
        Self {
            numerator: 4,
            denominator: 4,
        }
    }
}

impl fmt::Display for TimeSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

/// A position as bar, beat and tick. Bars and beats start at 1, ticks start at 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MusicalPosition {
    /// The bar, from 1.
    pub bar: u64,
    /// The beat in the bar, from 1.
    pub beat: u32,
    /// The tick in the beat, from 0.
    pub tick: u32,
}

impl MusicalPosition {
    /// Give the musical position of `ticks` in the time signature `signature`.
    ///
    /// A negative value gives the start position 1.1.0.
    pub fn from_ticks(ticks: f64, signature: TimeSignature) -> Self {
        let ticks = ticks.max(0.0).floor() as u64;
        let per_bar = u64::from(signature.ticks_per_bar());
        let per_beat = u64::from(signature.ticks_per_beat());
        let in_bar = ticks % per_bar;
        Self {
            bar: ticks / per_bar + 1,
            beat: (in_bar / per_beat) as u32 + 1,
            tick: (in_bar % per_beat) as u32,
        }
    }
}

impl fmt::Display for MusicalPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{:03}", self.bar, self.beat, self.tick)
    }
}

/// Give the tick position of the start of `bar`. Bars start at 1.
pub fn bar_to_ticks(bar: u64, signature: TimeSignature) -> f64 {
    (bar.saturating_sub(1) * u64::from(signature.ticks_per_bar())) as f64
}

/// The conversion between ticks and samples.
///
/// Version 1.0 has one tempo for the full timeline. The functions take
/// absolute positions, so a later version can add tempo changes without a
/// change of the API.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoMap {
    sample_rate: f64,
    tempo: f64,
}

impl TempoMap {
    /// Make a tempo map. The tempo is clamped to [`MIN_TEMPO`]..=[`MAX_TEMPO`].
    ///
    /// `sample_rate` is in Hz. `tempo` is in quarter notes per minute.
    pub fn new(sample_rate: f64, tempo: f64) -> Self {
        Self {
            sample_rate,
            tempo: clamp_tempo(tempo),
        }
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// The tempo in quarter notes per minute.
    pub fn tempo(&self) -> f64 {
        self.tempo
    }

    /// Change the tempo. The value is clamped to [`MIN_TEMPO`]..=[`MAX_TEMPO`].
    pub fn set_tempo(&mut self, tempo: f64) {
        self.tempo = clamp_tempo(tempo);
    }

    /// Give the number of samples in one tick.
    pub fn samples_per_tick(&self) -> f64 {
        self.sample_rate * 60.0 / (self.tempo * f64::from(TICKS_PER_QUARTER))
    }

    /// Give the number of ticks in one sample.
    pub fn ticks_per_sample(&self) -> f64 {
        1.0 / self.samples_per_tick()
    }

    /// Give the sample position of a tick position.
    pub fn ticks_to_samples(&self, ticks: f64) -> f64 {
        ticks * self.samples_per_tick()
    }

    /// Give the tick position of a sample position.
    pub fn samples_to_ticks(&self, samples: f64) -> f64 {
        samples * self.ticks_per_sample()
    }
}

/// Give `tempo` in the range [`MIN_TEMPO`]..=[`MAX_TEMPO`]. NaN gives [`DEFAULT_TEMPO`].
fn clamp_tempo(tempo: f64) -> f64 {
    if tempo.is_nan() {
        return DEFAULT_TEMPO;
    }
    tempo.clamp(MIN_TEMPO, MAX_TEMPO)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(numerator: u8, denominator: u8) -> TimeSignature {
        TimeSignature::new(numerator, denominator).unwrap()
    }

    #[test]
    fn time_signature_lengths() {
        assert_eq!(sig(4, 4).ticks_per_beat(), 960);
        assert_eq!(sig(4, 4).ticks_per_bar(), 3840);
        assert_eq!(sig(6, 8).ticks_per_beat(), 480);
        assert_eq!(sig(6, 8).ticks_per_bar(), 2880);
        assert_eq!(sig(3, 2).ticks_per_bar(), 5760);
    }

    #[test]
    fn invalid_time_signatures() {
        assert!(TimeSignature::new(0, 4).is_none());
        assert!(TimeSignature::new(33, 4).is_none());
        assert!(TimeSignature::new(4, 3).is_none());
        assert!(TimeSignature::new(4, 0).is_none());
        assert!(TimeSignature::new(4, 64).is_none());
    }

    #[test]
    fn quarter_note_at_120_bpm_is_half_second() {
        let map = TempoMap::new(48_000.0, 120.0);
        assert_eq!(map.ticks_to_samples(960.0), 24_000.0);
        assert_eq!(map.samples_to_ticks(24_000.0), 960.0);
    }

    #[test]
    fn conversion_round_trip() {
        for tempo in [20.0, 87.5, 120.0, 133.0, 999.0] {
            let map = TempoMap::new(44_100.0, tempo);
            for ticks in [0.0, 1.0, 960.0, 12_345.5, 1.0e7] {
                let back = map.samples_to_ticks(map.ticks_to_samples(ticks));
                assert!(
                    (back - ticks).abs() < 1e-6 * ticks.max(1.0),
                    "{tempo} {ticks}"
                );
            }
        }
    }

    #[test]
    fn tempo_is_clamped() {
        assert_eq!(TempoMap::new(48_000.0, 1.0).tempo(), MIN_TEMPO);
        assert_eq!(TempoMap::new(48_000.0, 5_000.0).tempo(), MAX_TEMPO);
        assert_eq!(TempoMap::new(48_000.0, f64::NAN).tempo(), DEFAULT_TEMPO);
    }

    #[test]
    fn musical_position_from_ticks() {
        let s = sig(4, 4);
        let pos = |ticks: f64| MusicalPosition::from_ticks(ticks, s).to_string();
        assert_eq!(pos(0.0), "1.1.000");
        assert_eq!(pos(959.9), "1.1.959");
        assert_eq!(pos(960.0), "1.2.000");
        assert_eq!(pos(3840.0 * 2.0 + 960.0 * 3.0 + 10.0), "3.4.010");
        assert_eq!(pos(-5.0), "1.1.000");
    }

    #[test]
    fn musical_position_in_six_eight() {
        let pos = MusicalPosition::from_ticks(2880.0 + 480.0 * 5.0, sig(6, 8));
        assert_eq!(pos.to_string(), "2.6.000");
    }

    #[test]
    fn bar_start_in_ticks() {
        assert_eq!(bar_to_ticks(1, sig(4, 4)), 0.0);
        assert_eq!(bar_to_ticks(3, sig(4, 4)), 7680.0);
        assert_eq!(bar_to_ticks(0, sig(4, 4)), 0.0);
    }
}
