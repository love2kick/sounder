//! Musical time: ticks, tempo, time signature and the conversion to samples.
//!
//! The engine counts time in samples. The musical time unit is the tick:
//! [`TICKS_PER_QUARTER`] ticks for each quarter note. [`TempoMap`] converts
//! ticks to samples and samples to ticks at one tempo. [`TempoTimeline`] adds
//! tempo and time signature changes at ticks on the timeline: between two
//! changes the tempo is constant, so each conversion is a sum of exact parts.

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
    // In floating point: a huge bar number must not overflow.
    bar.saturating_sub(1) as f64 * f64::from(signature.ticks_per_bar())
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

/// The tempo and the time signature from one tick of the timeline on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoState {
    /// The tempo in quarter notes per minute.
    pub tempo: f64,
    /// The time signature.
    pub signature: TimeSignature,
    /// The tick where the time signature started: the bar lines count from it.
    pub bar_origin: f64,
    /// The bar number (from 1) at `bar_origin`.
    pub first_bar: u64,
}

impl TempoState {
    /// Make the state at the start of the timeline.
    pub fn start(tempo: f64, signature: TimeSignature) -> Self {
        Self {
            tempo: clamp_tempo(tempo),
            signature,
            bar_origin: 0.0,
            first_bar: 1,
        }
    }

    /// Give the musical position of `ticks`. `ticks` is at or after `bar_origin`.
    pub fn position(&self, ticks: f64) -> MusicalPosition {
        let mut position = MusicalPosition::from_ticks(ticks - self.bar_origin, self.signature);
        position.bar += self.first_bar - 1;
        position
    }
}

/// A change of the tempo or the time signature at a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoChange {
    /// The tick of the change, after 0.
    pub tick: f64,
    /// The state from the tick on.
    pub state: TempoState,
}

/// The tempo and time signature changes of the timeline.
///
/// The state before the first change is the start state. A tempo change
/// keeps the bar lines. A time signature change starts new bar lines at its
/// tick. A project without changes gives the same values as [`TempoMap`].
#[derive(Debug, Clone, PartialEq)]
pub struct TempoTimeline {
    sample_rate: f64,
    start: TempoState,
    changes: Vec<TempoChange>,
    /// The sample position of each change.
    samples: Vec<f64>,
}

impl TempoTimeline {
    /// Make a timeline without changes.
    pub fn constant(sample_rate: f64, tempo: f64, signature: TimeSignature) -> Self {
        Self::new(sample_rate, tempo, signature, &[], &[])
    }

    /// Make a timeline.
    ///
    /// `tempos` and `signatures` are (tick, value) pairs in any order. A value
    /// at tick 0 or before changes the start state. Of two values at the same
    /// tick, the last one stays. A time signature change that is not on a bar
    /// line of the signature before it moves to the next bar line.
    pub fn new(
        sample_rate: f64,
        tempo: f64,
        signature: TimeSignature,
        tempos: &[(f64, f64)],
        signatures: &[(f64, TimeSignature)],
    ) -> Self {
        let mut start = TempoState::start(tempo, signature);
        let mut ticks: Vec<f64> = tempos
            .iter()
            .map(|t| t.0)
            .chain(signatures.iter().map(|s| s.0))
            .filter(|tick| tick.is_finite())
            .collect();
        ticks.sort_by(f64::total_cmp);
        ticks.dedup();
        let last_at =
            |list: &[(f64, f64)], tick: f64| list.iter().rev().find(|t| t.0 == tick).map(|t| t.1);
        let sig_at = |tick: f64| signatures.iter().rev().find(|s| s.0 == tick).map(|s| s.1);
        let mut changes: Vec<TempoChange> = Vec::new();
        for tick in ticks {
            let mut state = changes.last().map_or(start, |c| c.state);
            let tempo = last_at(tempos, tick);
            let signature = sig_at(tick);
            if let Some(tempo) = tempo {
                state.tempo = clamp_tempo(tempo);
            }
            if tick <= 0.0 {
                if let Some(signature) = signature {
                    state.signature = signature;
                }
                start = state;
                continue;
            }
            let mut at = tick;
            if let Some(signature) = signature {
                // A new signature starts on the next bar line of the signature before it.
                let bar = f64::from(state.signature.ticks_per_bar());
                let bars = ((tick - state.bar_origin) / bar - 1e-9).ceil().max(0.0);
                at = state.bar_origin + bars * bar;
                state.first_bar += bars as u64;
                state.bar_origin = at;
                state.signature = signature;
            }
            if let Some(last) = changes.last_mut().filter(|c| c.tick == at) {
                last.state = state;
            } else if at == tick || signature.is_some() {
                changes.push(TempoChange { tick: at, state });
            }
        }
        changes.sort_by(|a, b| a.tick.total_cmp(&b.tick));
        changes.dedup_by(|b, a| {
            if a.tick == b.tick {
                a.state = b.state;
                true
            } else {
                false
            }
        });
        let mut samples = Vec::with_capacity(changes.len());
        let mut state = start;
        let (mut tick, mut sample) = (0.0, 0.0);
        for change in &changes {
            sample += (change.tick - tick) * samples_per_tick(sample_rate, state.tempo);
            samples.push(sample);
            tick = change.tick;
            state = change.state;
        }
        Self {
            sample_rate,
            start,
            changes,
            samples,
        }
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// The state at the start of the timeline.
    pub fn start(&self) -> TempoState {
        self.start
    }

    /// The changes, sorted by tick.
    pub fn changes(&self) -> &[TempoChange] {
        &self.changes
    }

    /// Tell if the timeline has no changes.
    pub fn is_constant(&self) -> bool {
        self.changes.is_empty()
    }

    /// Give the index of the last change at or before `tick`, or `None` before all changes.
    fn change_before(&self, tick: f64) -> Option<usize> {
        self.changes
            .partition_point(|c| c.tick <= tick)
            .checked_sub(1)
    }

    /// Give the state at `tick`.
    pub fn state_at(&self, tick: f64) -> TempoState {
        self.change_before(tick)
            .map_or(self.start, |index| self.changes[index].state)
    }

    /// Give the tempo at `tick` in quarter notes per minute.
    pub fn tempo_at(&self, tick: f64) -> f64 {
        self.state_at(tick).tempo
    }

    /// Give the musical position of `ticks`.
    pub fn position(&self, ticks: f64) -> MusicalPosition {
        self.state_at(ticks.max(0.0)).position(ticks.max(0.0))
    }

    /// Give the sample position of a tick position.
    pub fn ticks_to_samples(&self, ticks: f64) -> f64 {
        match self.change_before(ticks) {
            None => ticks * samples_per_tick(self.sample_rate, self.start.tempo),
            Some(index) => {
                let change = &self.changes[index];
                self.samples[index]
                    + (ticks - change.tick) * samples_per_tick(self.sample_rate, change.state.tempo)
            }
        }
    }

    /// Give the tick position of a sample position.
    pub fn samples_to_ticks(&self, samples: f64) -> f64 {
        match self
            .samples
            .partition_point(|s| *s <= samples)
            .checked_sub(1)
        {
            None => samples / samples_per_tick(self.sample_rate, self.start.tempo),
            Some(index) => {
                let change = &self.changes[index];
                change.tick
                    + (samples - self.samples[index])
                        / samples_per_tick(self.sample_rate, change.state.tempo)
            }
        }
    }

    /// Give the bar lines from `from` to `to` (ticks): the tick and the bar number of each.
    pub fn bar_lines(&self, from: f64, to: f64) -> Vec<(f64, u64)> {
        let mut lines = Vec::new();
        let mut state = self.state_at(from.max(0.0));
        let mut next = self.change_before(from.max(0.0)).map_or(0, |i| i + 1);
        let bar = |state: &TempoState| f64::from(state.signature.ticks_per_bar());
        let mut index = ((from.max(0.0) - state.bar_origin) / bar(&state))
            .floor()
            .max(0.0) as u64;
        loop {
            let tick = state.bar_origin + index as f64 * bar(&state);
            if let Some(change) = self.changes.get(next)
                && tick >= change.tick - 1e-9
            {
                state = change.state;
                next += 1;
                index = ((tick - state.bar_origin) / bar(&state)).ceil().max(0.0) as u64;
                continue;
            }
            if tick > to || lines.len() > 100_000 {
                break;
            }
            lines.push((tick, state.first_bar + index));
            index += 1;
        }
        lines
    }

    /// Give the tick of the start of `bar` (from 1).
    pub fn bar_tick(&self, bar: u64) -> f64 {
        let state = self
            .changes
            .iter()
            .rev()
            .map(|c| c.state)
            .find(|s| s.first_bar <= bar)
            .unwrap_or(self.start);
        state.bar_origin
            + (bar.max(1) - state.first_bar.min(bar.max(1))) as f64
                * f64::from(state.signature.ticks_per_bar())
    }
}

/// Give the number of samples in one tick at `tempo` (quarter notes per minute).
pub fn samples_per_tick(sample_rate: f64, tempo: f64) -> f64 {
    sample_rate * 60.0 / (tempo * f64::from(TICKS_PER_QUARTER))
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
    fn timeline_without_changes_matches_tempo_map() {
        let map = TempoMap::new(48_000.0, 133.0);
        let timeline = TempoTimeline::constant(48_000.0, 133.0, sig(4, 4));
        for ticks in [0.0, 17.5, 960.0, 1.0e6] {
            assert_eq!(
                timeline.ticks_to_samples(ticks),
                map.ticks_to_samples(ticks)
            );
        }
    }

    #[test]
    fn tempo_change_converts_in_parts() {
        // 4 bars at 120 BPM (192000 samples), then 90 BPM.
        let timeline = TempoTimeline::new(48_000.0, 120.0, sig(4, 4), &[(15_360.0, 90.0)], &[]);
        assert_eq!(timeline.ticks_to_samples(15_360.0), 384_000.0);
        let quarter_at_90 = 48_000.0 * 60.0 / 90.0;
        let at = timeline.ticks_to_samples(15_360.0 + 960.0);
        assert!((at - (384_000.0 + quarter_at_90)).abs() < 1e-6);
        assert!((timeline.samples_to_ticks(at) - 16_320.0).abs() < 1e-6);
        assert_eq!(timeline.tempo_at(100.0), 120.0);
        assert_eq!(timeline.tempo_at(20_000.0), 90.0);
    }

    #[test]
    fn signature_change_moves_to_bar_line_and_counts_bars() {
        let timeline = TempoTimeline::new(48_000.0, 120.0, sig(4, 4), &[], &[(7_000.0, sig(3, 4))]);
        assert_eq!(timeline.changes()[0].tick, 7_680.0);
        assert_eq!(timeline.position(7_680.0).to_string(), "3.1.000");
        assert_eq!(timeline.position(7_680.0 + 2_880.0).to_string(), "4.1.000");
        assert_eq!(timeline.bar_tick(4), 7_680.0 + 2_880.0);
        let lines: Vec<u64> = timeline
            .bar_lines(0.0, 14_000.0)
            .iter()
            .map(|l| l.1)
            .collect();
        assert_eq!(lines, [1, 2, 3, 4, 5]);
        assert_eq!(timeline.bar_lines(0.0, 13_000.0)[3].0, 10_560.0);
    }

    #[test]
    fn change_at_tick_zero_sets_start() {
        let timeline = TempoTimeline::new(48_000.0, 120.0, sig(4, 4), &[(0.0, 60.0)], &[]);
        assert!(timeline.is_constant());
        assert_eq!(timeline.start().tempo, 60.0);
    }

    #[test]
    fn bar_start_in_ticks() {
        assert_eq!(bar_to_ticks(1, sig(4, 4)), 0.0);
        assert_eq!(bar_to_ticks(3, sig(4, 4)), 7680.0);
        assert_eq!(bar_to_ticks(0, sig(4, 4)), 0.0);
    }
}
