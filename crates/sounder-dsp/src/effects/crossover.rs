//! A crossover that splits a signal into 1 to 4 bands.
//!
//! Each split is a Linkwitz-Riley filter of the fourth order (24 dB per
//! octave): two Butterworth sections in a row. A band below a split also goes
//! through the all-pass of that split. Thus the bands add up to a signal with
//! the level of the input at each frequency, for all places of the splits.

use std::f32::consts::SQRT_2;

use crate::filter::{Svf, SvfCoefficients};
use crate::oversample::PART;

/// The highest number of bands.
pub const MAX_BANDS: usize = 4;

/// The highest number of splits.
pub const MAX_SPLITS: usize = MAX_BANDS - 1;

/// The smallest ratio of two splits: 1/3 octave.
pub const MIN_RATIO: f32 = 1.259_921;

/// The highest split as a part of the sample rate.
const MAX_SPLIT_RATIO: f32 = 0.45;

/// The samples of each band of one part of a block.
pub type BandParts = [[f32; PART]; MAX_BANDS];

/// Give the splits that a crossover uses for the wanted ones in Hz: at least
/// 1/3 octave apart, in rising order and below the limit of the sample rate.
pub fn spaced(mut splits: [f32; MAX_SPLITS], count: usize, rate: f32) -> [f32; MAX_SPLITS] {
    let used = &mut splits[..count];
    for n in 1..used.len() {
        used[n] = used[n].max(used[n - 1] * MIN_RATIO);
    }
    let mut limit = rate * MAX_SPLIT_RATIO;
    for split in used.iter_mut().rev() {
        *split = split.min(limit);
        limit = *split / MIN_RATIO;
    }
    splits
}

/// The splits of a crossover with their coefficients, for all channels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Splits {
    count: usize,
    hz: [f32; MAX_SPLITS],
    coefficients: [SvfCoefficients; MAX_SPLITS],
}

impl Splits {
    /// Make the splits for `bands` bands (1 to [`MAX_BANDS`]) from the wanted
    /// frequencies in Hz (see [`spaced`]).
    pub fn new(hz: [f32; MAX_SPLITS], bands: usize, rate: f32) -> Self {
        let count = bands.clamp(1, MAX_BANDS) - 1;
        let hz = spaced(hz, count, rate);
        Self {
            count,
            hz,
            coefficients: hz.map(|hz| SvfCoefficients::new(hz, SQRT_2, rate)),
        }
    }

    /// Give the frequencies in Hz between the bands, from low to high.
    pub fn hz(&self) -> &[f32] {
        &self.hz[..self.count]
    }

    /// Give the gain of band `band` (from 0) as a power factor at a frequency in Hz.
    pub fn power(&self, band: usize, hz: f32, rate: f32) -> f64 {
        // Two equal sections in a row: the square of the power of one.
        let section = |n: usize| self.coefficients[n].powers(hz, rate).map(|p| p * p);
        let below: f64 = (0..band.min(self.count)).map(|n| section(n)[2]).product();
        if band < self.count {
            below * section(band)[0]
        } else {
            below
        }
    }
}

/// The filters of one split for one channel.
#[derive(Debug, Clone, Copy, Default)]
struct Stage {
    /// The first section of the low and of the high side: they have the same state.
    first: Svf,
    low: Svf,
    high: Svf,
    /// The all-passes of the bands below this split, without the band next to it.
    all_passes: [Svf; MAX_BANDS - 2],
}

/// The filters of a crossover for one channel.
#[derive(Debug, Clone, Copy, Default)]
pub struct Crossover {
    stages: [Stage; MAX_SPLITS],
}

impl Crossover {
    /// Split a part of a block into the bands. `out` gets the bands from low
    /// to high. The bands above the number of `splits` do not change.
    pub fn process(&mut self, splits: &Splits, input: &[f32], out: &mut BandParts) {
        match splits.count {
            0 => out[0][..input.len()].copy_from_slice(input),
            1 => self.run::<1>(splits, input, out),
            2 => self.run::<2>(splits, input, out),
            _ => self.run::<3>(splits, input, out),
        }
    }

    /// Split a part with `N` splits.
    fn run<const N: usize>(&mut self, splits: &Splits, input: &[f32], out: &mut BandParts) {
        // Local copies: the compiler keeps the values in registers.
        let mut stages: [Stage; N] = std::array::from_fn(|n| self.stages[n]);
        let coefficients: [SvfCoefficients; N] = std::array::from_fn(|n| splits.coefficients[n]);
        for (frame, x) in input.iter().enumerate() {
            let mut rest = *x;
            for (n, (stage, c)) in stages.iter_mut().zip(&coefficients).enumerate() {
                let first = stage.first.process_with(rest, c);
                out[n][frame] = stage.low.process_with(first.low, c).low;
                rest = stage.high.process_with(first.high, c).high;
                for (all_pass, band) in stage.all_passes.iter_mut().zip(&mut out[..n]) {
                    let sample = &mut band[frame];
                    *sample -= 2.0 * c.k * all_pass.process_with(*sample, c).band;
                }
            }
            out[N][frame] = rest;
        }
        self.stages[..N].copy_from_slice(&stages);
    }

    /// Tell if all filters hold silence.
    pub fn is_clear(&self) -> bool {
        self.stages.iter().all(|stage| {
            let main = [&stage.first, &stage.low, &stage.high];
            main.into_iter().chain(&stage.all_passes).all(Svf::is_clear)
        })
    }

    /// Clear all filters.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::analysis::rms;

    const SPLITS: [[f32; 3]; 3] = [
        [150.0, 1_200.0, 5_000.0],
        // As near as they can be.
        [1_000.0, 1_000.0, 1_000.0],
        [40.0, 60.0, 16_000.0],
    ];

    /// Run a sine through the crossover and give the samples of each band.
    fn run(splits: &Splits, hz: f32, rate: f32) -> [Vec<f32>; MAX_BANDS] {
        let mut crossover = Crossover::default();
        let mut bands: [Vec<f32>; MAX_BANDS] = Default::default();
        let input: Vec<f32> = (0..rate as usize)
            .map(|n| (f64::from(hz) * n as f64 / f64::from(rate)).fract() as f32)
            .map(|phase| (2.0 * PI * phase).sin())
            .collect();
        for part in input.chunks(PART) {
            let mut out = [[0.0; PART]; MAX_BANDS];
            crossover.process(splits, part, &mut out);
            for (band, out) in bands.iter_mut().zip(&out) {
                band.extend(&out[..part.len()]);
            }
        }
        bands
    }

    fn level_db(samples: &[f32]) -> f32 {
        // The last half: the filters are settled.
        20.0 * (rms(&samples[samples.len() / 2..]) * std::f32::consts::SQRT_2).log10()
    }

    #[test]
    fn the_sum_of_the_bands_is_flat() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for hz in SPLITS {
                for bands in 1..=MAX_BANDS {
                    let splits = Splits::new(hz, bands, rate);
                    for tone in [20.0, 100.0, 800.0, 1_100.0, 5_000.0, 20_000.0] {
                        let out = run(&splits, tone, rate);
                        let sum: Vec<f32> = (0..out[0].len())
                            .map(|n| out.iter().map(|band| band[n]).sum())
                            .collect();
                        let db = level_db(&sum);
                        assert!(db.abs() < 0.1, "{bands} at {hz:?}, {tone} Hz: {db}");
                    }
                }
            }
        }
    }

    /// The curve of the window is the level of the band.
    #[test]
    fn the_power_is_the_level_of_the_band() {
        let splits = Splits::new(SPLITS[0], 4, 48_000.0);
        for tone in [100.0, 150.0, 700.0, 3_000.0, 9_000.0] {
            let out = run(&splits, tone, 48_000.0);
            for (band, out) in out.iter().enumerate() {
                let expected = 10.0 * splits.power(band, tone, 48_000.0).log10() as f32;
                let db = level_db(out);
                let near = (db - expected).abs() < 0.1 || db.max(expected) < -80.0;
                assert!(near, "band {band}, {tone} Hz: {db} {expected}");
            }
        }
        // A band is 6 dB down at its split.
        let db = 10.0 * splits.power(0, 150.0, 48_000.0).log10();
        assert!((db + 6.02).abs() < 0.01, "{db}");
    }

    #[test]
    fn splits_stay_apart_and_below_the_limit() {
        for wanted in [
            [5_000.0, 200.0, 40.0],
            [16_000.0, 16_000.0, 16_000.0],
            [40.0, 40.0, 40.0],
        ] {
            for rate in [44_100.0, 96_000.0] {
                let hz = spaced(wanted, 3, rate);
                assert!(hz[2] <= 0.45 * rate, "{hz:?}");
                assert!(hz[0] >= 39.9, "{hz:?}");
                for pair in hz.windows(2) {
                    assert!(pair[1] / pair[0] > MIN_RATIO - 1e-3, "{hz:?}");
                }
            }
        }
        // Only the splits in use count.
        let hz = spaced([150.0, 100.0, 90.0], 1, 48_000.0);
        assert_eq!(hz[0], 150.0);
        assert_eq!(Splits::new([150.0; 3], 1, 48_000.0).hz(), []);
    }
}
