//! A low-frequency oscillator (LFO) with a free rate or a rate in note values.

use std::f32::consts::TAU;
use std::ops::Range;

use crate::transport::TransportInfo;

/// The wave shape of an [`Lfo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfoShape {
    /// A sine.
    Sine,
    /// A triangle.
    Triangle,
    /// A rising ramp.
    SawUp,
    /// A falling ramp.
    SawDown,
    /// A square.
    Square,
    /// A new random value at the start of each cycle (sample and hold).
    SampleHold,
    /// A random value that glides to the next random value during each cycle.
    Random,
}

impl LfoShape {
    /// All shapes, in the order of the parameter steps.
    pub const ALL: [Self; 7] = [
        Self::Sine,
        Self::Triangle,
        Self::SawUp,
        Self::SawDown,
        Self::Square,
        Self::SampleHold,
        Self::Random,
    ];

    /// The names of the shapes for a stepped parameter.
    pub const NAMES: [&str; 7] = [
        "Sine", "Triangle", "Saw up", "Saw down", "Square", "S&H", "Random",
    ];

    /// Give the shape for a parameter step. A step out of range gives a sine.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Sine)
    }
}

/// The note values of a synced LFO, as names for a stepped parameter.
pub const SYNC_NAMES: [&str; 10] = [
    "Free", "4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/8 T", "1/16", "1/32",
];

/// The cycle length in quarter notes for each step of [`SYNC_NAMES`]. Step 0 is free.
const SYNC_BEATS: [f64; 10] = [0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 0.125];

/// Give the cycle length in quarter notes for a sync step, or `None` for a free rate.
pub fn sync_beats(step: f32) -> Option<f64> {
    let index = step.max(0.0).round() as usize;
    SYNC_BEATS.get(index).copied().filter(|beats| *beats > 0.0)
}

/// The phase up to which [`Lfo::skip`] of a synced LFO can jump: the rounding
/// of a position does not reach the wrap at 1 from there.
const WRAP_MARGIN: f64 = 0.99;

/// The phase at which a cycle that plays one time stops.
pub(crate) const LAST_PHASE: f64 = 0.999_99;

/// Give the phase step of one frame for a free or a stopped synced LFO.
fn free_increment(
    rate: f32,
    sync: Option<f64>,
    transport: &TransportInfo,
    sample_rate: f32,
) -> f64 {
    match sync {
        Some(beats) => transport.tempo / 60.0 / beats / f64::from(sample_rate),
        None => f64::from(rate) / f64::from(sample_rate),
    }
}

/// Give `x.rem_euclid(1.0)`. From 0 up the subtraction is exact, so it gives
/// the same bits without the slow remainder.
fn fraction(x: f64) -> f64 {
    if x >= 0.0 {
        x - x.floor()
    } else {
        x.rem_euclid(1.0)
    }
}

/// A low-frequency oscillator. The output goes from -1 to 1.
///
/// With a synced rate and a playing transport, the phase follows the song
/// position: the LFO stays in time after a jump. Otherwise it runs free.
#[derive(Debug, Clone, Copy)]
pub struct Lfo {
    /// The phase in cycles, from 0 to 1.
    phase: f64,
    /// The random value at the start and at the end of the current cycle.
    random: (f32, f32),
    seed: u32,
}

impl Lfo {
    /// Make an LFO at phase `phase` (in cycles). `seed` starts the random shapes.
    pub fn new(phase: f32, seed: u32) -> Self {
        let mut lfo = Self {
            phase: f64::from(phase.rem_euclid(1.0)),
            random: (0.0, 0.0),
            seed: seed.max(1),
        };
        lfo.random = (lfo.next_random(), lfo.next_random());
        lfo
    }

    /// Set the phase in cycles, for example at a note start (key sync).
    pub fn reset(&mut self, phase: f32) {
        self.phase = f64::from(phase.rem_euclid(1.0));
    }

    /// Give the random value at the start and at the end of the cycle.
    pub(crate) fn random_ends(&self) -> (f32, f32) {
        self.random
    }

    /// Set the random value at the start and at the end of the cycle.
    pub(crate) fn set_random_ends(&mut self, ends: (f32, f32)) {
        self.random = ends;
    }

    /// Give the phase in cycles, from 0 to 1.
    pub fn phase(&self) -> f32 {
        self.phase as f32
    }

    /// Give the next value and move the phase by one frame.
    ///
    /// `rate` is the rate in Hz for a free LFO. `sync` is the cycle length in
    /// quarter notes for a synced LFO (see [`sync_beats`]): then `rate` is
    /// not used, and the rate comes from the tempo.
    pub fn next_value(
        &mut self,
        shape: LfoShape,
        rate: f32,
        sync: Option<f64>,
        transport: &TransportInfo,
        sample_rate: f32,
    ) -> f32 {
        let value = self.value_at(shape, 0.0);
        self.advance(rate, sync, transport, sample_rate);
        value
    }

    /// Move the phase by one frame like [`Lfo::next_value`], without the value.
    pub fn advance(
        &mut self,
        rate: f32,
        sync: Option<f64>,
        transport: &TransportInfo,
        sample_rate: f32,
    ) {
        let increment = match sync {
            Some(beats) if transport.playing => {
                self.move_to(fraction(transport.beats / beats));
                transport.beats_per_frame / beats
            }
            _ => free_increment(rate, sync, transport, sample_rate),
        };
        self.move_to(self.phase + increment);
    }

    /// Move the phase over the frames `frames` after `transport`, with the same
    /// bits as [`Lfo::advance`] with `transport.advanced(n)` for each frame `n`.
    ///
    /// A silent synth uses it: its LFOs run on for the next note.
    pub fn skip(
        &mut self,
        frames: Range<u32>,
        rate: f32,
        sync: Option<f64>,
        transport: &TransportInfo,
        sample_rate: f32,
    ) {
        if let Some(beats) = sync.filter(|_| transport.playing) {
            let Range { mut start, end } = frames;
            while start < end {
                self.advance(rate, sync, &transport.advanced(start), sample_rate);
                start += 1;
                // The phase follows the song position. Up to the next wrap,
                // only the last frame of a jump counts.
                let to_wrap = (WRAP_MARGIN - self.phase) / (transport.beats_per_frame / beats);
                if to_wrap > 2.0 {
                    start = start
                        .saturating_add(to_wrap as u32 - 1)
                        .min(end - 1)
                        .max(start);
                }
            }
            return;
        }
        let increment = free_increment(rate, sync, transport, sample_rate);
        for _ in frames {
            self.move_to(self.phase + increment);
        }
    }

    /// Move the phase by `frames` frames of a free or a stopped synced LFO
    /// in one step, like `frames` calls of [`Lfo::advance`] up to the
    /// rounding of the sum. A wrap gives one new random cycle: use it only for
    /// the shapes that do not use the random values.
    pub fn advance_frames(
        &mut self,
        frames: usize,
        rate: f32,
        sync: Option<f64>,
        transport: &TransportInfo,
        sample_rate: f32,
    ) {
        let increment = free_increment(rate, sync, transport, sample_rate);
        self.move_to(self.phase + increment * frames as f64);
    }

    /// Move the phase by `frames` frames of a free or a stopped synced LFO. It stops at the end of
    /// the cycle ([`LAST_PHASE`]).
    pub(crate) fn advance_to_end(
        &mut self,
        frames: u32,
        rate: f32,
        sync: Option<f64>,
        transport: &TransportInfo,
        sample_rate: f32,
    ) {
        let increment = free_increment(rate, sync, transport, sample_rate);
        self.phase = (self.phase + increment * f64::from(frames)).min(LAST_PHASE);
    }

    /// Give the value at the current phase plus `offset` cycles. The phase does not move.
    ///
    /// Stereo effects use it for the second side: the same LFO with a phase offset.
    pub fn value_at(&self, shape: LfoShape, offset: f32) -> f32 {
        let t = (self.phase as f32 + offset).rem_euclid(1.0);
        match shape {
            LfoShape::Sine => (t * TAU).sin(),
            LfoShape::Triangle => 1.0 - 4.0 * ((t + 0.25).rem_euclid(1.0) - 0.5).abs(),
            LfoShape::SawUp => 2.0 * t - 1.0,
            LfoShape::SawDown => 1.0 - 2.0 * t,
            LfoShape::Square => {
                if t < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            LfoShape::SampleHold => self.random.0,
            LfoShape::Random => {
                // A smooth (cosine) glide from one random value to the next.
                let x = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
                self.random.0 + (self.random.1 - self.random.0) * x
            }
        }
    }

    /// Move the phase. A wrap starts a new random cycle.
    fn move_to(&mut self, phase: f64) {
        let wrapped = phase >= 1.0 || phase < self.phase - 0.5;
        // The fast cases give the same bits as `rem_euclid`: `phase - 1.0` is
        // exact from 1 to 2.
        self.phase = if (0.0..1.0).contains(&phase) {
            phase
        } else if (1.0..2.0).contains(&phase) {
            phase - 1.0
        } else {
            phase.rem_euclid(1.0)
        };
        if wrapped {
            self.random = (self.random.1, self.next_random());
        }
    }

    /// Give a random value from -1 to 1 (xorshift).
    pub(crate) fn next_random(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 1_000.0;

    fn run(lfo: &mut Lfo, shape: LfoShape, rate: f32, frames: usize) -> Vec<f32> {
        let transport = TransportInfo::default();
        (0..frames)
            .map(|_| lfo.next_value(shape, rate, None, &transport, RATE))
            .collect()
    }

    #[test]
    fn all_shapes_stay_in_range() {
        for shape in LfoShape::ALL {
            let mut lfo = Lfo::new(0.0, 7);
            for value in run(&mut lfo, shape, 3.0, 2_000) {
                assert!((-1.0..=1.0).contains(&value), "{shape:?}: {value}");
            }
        }
    }

    #[test]
    fn a_skip_gives_the_same_bits_as_single_frames() {
        for (rate, sync, playing) in [
            (7.3, None, true),
            (0.0, sync_beats(9.0), true),
            (0.0, sync_beats(8.0), true),
            (0.0, sync_beats(7.0), false),
        ] {
            let transport = TransportInfo {
                playing,
                beats: 13.7,
                beats_per_frame: 0.011,
                ..TransportInfo::default()
            };
            let (mut single, mut skipped) = (Lfo::new(0.3, 5), Lfo::new(0.3, 5));
            for frame in 3..900 {
                single.advance(rate, sync, &transport.advanced(frame), RATE);
            }
            skipped.skip(3..900, rate, sync, &transport, RATE);
            assert_eq!(single.phase.to_bits(), skipped.phase.to_bits());
            assert_eq!((single.seed, single.random), (skipped.seed, skipped.random));
        }
        for x in [0.0, 0.25, 1.0, 3.999_999, 71_234.567_8, -0.25, -3.5] {
            assert_eq!(fraction(x).to_bits(), f64::rem_euclid(x, 1.0).to_bits());
        }
    }

    #[test]
    fn free_rate_gives_cycles_per_second() {
        let mut lfo = Lfo::new(0.0, 1);
        let values = run(&mut lfo, LfoShape::Square, 5.0, 1_000);
        let rises = values
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] > 0.0)
            .count();
        assert_eq!(rises, 4, "5 cycles in one second, the first starts high");
    }

    #[test]
    fn triangle_has_peaks_at_quarter_and_three_quarters() {
        let mut lfo = Lfo::new(0.25, 1);
        assert!((lfo.value_at(LfoShape::Triangle, 0.0) - 1.0).abs() < 1e-6);
        lfo.reset(0.75);
        assert!((lfo.value_at(LfoShape::Triangle, 0.0) + 1.0).abs() < 1e-6);
    }

    #[test]
    fn synced_lfo_follows_song_position() {
        let mut lfo = Lfo::new(0.9, 1);
        let transport = TransportInfo {
            playing: true,
            beats: 2.5,
            beats_per_frame: 0.0,
            ..TransportInfo::default()
        };
        // A cycle of one bar (4 quarters): beat 2.5 is phase 0.625.
        lfo.next_value(LfoShape::SawUp, 0.0, sync_beats(3.0), &transport, RATE);
        assert!((lfo.phase - 0.625).abs() < 1e-9);
    }

    #[test]
    fn sync_steps() {
        assert_eq!(sync_beats(0.0), None);
        assert_eq!(sync_beats(5.0), Some(1.0));
        assert_eq!(sync_beats(99.0), None);
    }

    #[test]
    fn sample_and_hold_changes_once_per_cycle() {
        let mut lfo = Lfo::new(0.0, 3);
        let values = run(&mut lfo, LfoShape::SampleHold, 10.0, 1_000);
        let changes = values.windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!(changes, 9);
    }
}
