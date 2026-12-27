//! Loudness measurement in real time: ITU-R BS.1770-4, EBU R 128, EBU Tech 3341 and 3342.
//!
//! [`LoudnessMeter`] takes stereo frames and gives:
//!
//! - the momentary loudness (400 ms window) and the short-term loudness (3 s window),
//! - the integrated loudness with the absolute gate at -70 LUFS and the relative gate 10 LU
//!   below,
//! - the loudness range (LRA): the distance from the 10th to the 95th percentile of the
//!   short-term values, with a relative gate 20 LU below,
//! - the true peak: the largest sample of a 4 times oversampled signal.
//!
//! The meter has fixed memory, so it runs on the audio thread. The gates use
//! histograms of 0.1 LU bins with the sum of the block powers of each bin. The
//! integrated value is exact except for the bin at the relative gate.

use std::f64::consts::PI;

use crate::analysis::{LOUDNESS_FLOOR, k_weighting_coefficients};

/// The length of one measure step in seconds. The momentary window has 4 steps.
pub const STEP_SECONDS: f64 = 0.1;

/// The steps of the momentary window (400 ms).
const MOMENTARY_STEPS: usize = 4;

/// The steps of the short-term window (3 s).
const SHORT_TERM_STEPS: usize = 30;

/// The width of one histogram bin in LU.
const BIN_LU: f64 = 0.1;

/// The highest loudness that the histograms keep apart. Louder blocks go into the top bin.
const HISTOGRAM_TOP: f64 = 10.0;

/// The number of histogram bins from [`LOUDNESS_FLOOR`] to [`HISTOGRAM_TOP`].
const BINS: usize = ((HISTOGRAM_TOP - LOUDNESS_FLOOR) / BIN_LU) as usize;

/// The oversampling factor of the true peak.
const OVERSAMPLING: usize = 4;

/// The filter taps of one oversampling phase.
const PHASE_TAPS: usize = 12;

/// The frames whose true peak the meter looks for together.
const PEAK_PART: usize = 32;

/// All taps of the oversampling filter.
const TAPS: usize = OVERSAMPLING * PHASE_TAPS;

/// The values of a loudness meter. Loudness values are in LUFS, the range in
/// LU and the true peak in dBTP. A value with no measure yet is `-inf`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    /// The loudness of the last 400 ms.
    pub momentary: f32,
    /// The loudness of the last 3 s.
    pub short_term: f32,
    /// The gated loudness since the last reset.
    pub integrated: f32,
    /// The loudness range since the last reset. 0 before 3 s of signal.
    pub range: f32,
    /// The largest true peak since the last reset.
    pub true_peak: f32,
    /// The time since the last reset in steps of 100 ms ([`STEP_SECONDS`]).
    pub steps: u32,
}

impl Default for Loudness {
    fn default() -> Self {
        Self {
            momentary: f32::NEG_INFINITY,
            short_term: f32::NEG_INFINITY,
            integrated: f32::NEG_INFINITY,
            range: 0.0,
            true_peak: f32::NEG_INFINITY,
            steps: 0,
        }
    }
}

/// A histogram of block loudness values: the count and the power sum of each 0.1 LU bin.
#[derive(Debug, Clone)]
struct Histogram {
    counts: [u32; BINS],
    powers: [f64; BINS],
}

impl Histogram {
    fn new() -> Self {
        Self {
            counts: [0; BINS],
            powers: [0.0; BINS],
        }
    }

    fn clear(&mut self) {
        self.counts = [0; BINS];
        self.powers = [0.0; BINS];
    }

    /// Add a block power. Blocks at or below the absolute gate stay out.
    fn add(&mut self, power: f64) {
        let loudness = loudness_of(power);
        if loudness <= LOUDNESS_FLOOR {
            return;
        }
        let bin = (((loudness - LOUDNESS_FLOOR) / BIN_LU) as usize).min(BINS - 1);
        self.counts[bin] += 1;
        self.powers[bin] += power;
    }

    /// Give the first bin above a loudness `gate`: the bins with the center above it.
    fn first_bin_above(gate: f64) -> usize {
        let center = (gate - LOUDNESS_FLOOR) / BIN_LU - 0.5;
        (center.max(-1.0).floor() as isize + 1).clamp(0, BINS as isize) as usize
    }

    /// Give the mean power of the bins from `first`, or `None` without blocks.
    fn mean_power(&self, first: usize) -> Option<f64> {
        let count: u64 = self.counts[first..].iter().map(|c| u64::from(*c)).sum();
        (count > 0).then(|| self.powers[first..].iter().sum::<f64>() / count as f64)
    }

    /// Give the gated mean loudness: the absolute gate, then a relative gate
    /// `relative` LU below the mean. `None` without blocks.
    fn gated_mean(&self, relative: f64) -> Option<f64> {
        let absolute = self.mean_power(0)?;
        let first = Self::first_bin_above(loudness_of(absolute) - relative);
        self.mean_power(first).map(loudness_of)
    }

    /// Give the loudness range: the 10th to the 95th percentile of the blocks
    /// above the relative gate 20 LU below the mean (EBU Tech 3342).
    fn range(&self) -> f64 {
        let Some(absolute) = self.mean_power(0) else {
            return 0.0;
        };
        let first = Self::first_bin_above(loudness_of(absolute) - 20.0);
        let total: u64 = self.counts[first..].iter().map(|c| u64::from(*c)).sum();
        if total == 0 {
            return 0.0;
        }
        let percentile = |part: f64| {
            let wanted = (part * total as f64).ceil().max(1.0) as u64;
            let mut seen = 0;
            for (bin, count) in self.counts.iter().enumerate().skip(first) {
                seen += u64::from(*count);
                if seen >= wanted {
                    return LOUDNESS_FLOOR + (bin as f64 + 0.5) * BIN_LU;
                }
            }
            HISTOGRAM_TOP
        };
        (percentile(0.95) - percentile(0.10)).max(0.0)
    }
}

/// One biquad stage in direct form I.
#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    coefficients: [f64; 5],
    state: [f64; 4],
}

impl Biquad {
    fn process(&mut self, x: f64) -> f64 {
        let [b0, b1, b2, a1, a2] = self.coefficients;
        let [x1, x2, y1, y2] = self.state;
        let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        self.state = [x, x1, y, y1];
        y
    }
}

/// The true peak of one channel: a polyphase interpolation filter with its history.
#[derive(Debug, Clone, Copy)]
struct TruePeak {
    /// Each sample two times, [`PHASE_TAPS`] apart, so the last samples are one slice.
    history: [f32; 2 * PHASE_TAPS],
    position: usize,
}

impl TruePeak {
    fn new() -> Self {
        Self {
            history: [0.0; 2 * PHASE_TAPS],
            position: 0,
        }
    }

    /// Give the largest absolute value of the sample and the interpolated samples before it.
    fn process(&mut self, sample: f32, phases: &[[f32; PHASE_TAPS]; OVERSAMPLING]) -> f32 {
        sample.abs().max(self.interpolate(sample, phases))
    }

    /// Add a sample to the history.
    #[inline]
    fn push(&mut self, sample: f32) {
        self.position = crate::delay::wrap_next(self.position, PHASE_TAPS);
        self.history[self.position] = sample;
        self.history[self.position + PHASE_TAPS] = sample;
    }

    /// Give the largest absolute sample of the history.
    fn highest(&self) -> f32 {
        let newest = &self.history[..PHASE_TAPS];
        newest.iter().fold(0.0, |peak: f32, x| peak.max(x.abs()))
    }

    /// Add a sample and give the largest absolute value of the interpolated
    /// samples, about [`TRUE_PEAK_DELAY`] frames before it.
    fn interpolate(&mut self, sample: f32, phases: &[[f32; PHASE_TAPS]; OVERSAMPLING]) -> f32 {
        self.push(sample);
        // The newest sample is last in the window.
        let window = &self.history[self.position + 1..=self.position + PHASE_TAPS];
        let mut peak = 0.0_f32;
        for taps in phases {
            let value: f32 = taps.iter().rev().zip(window).map(|(t, x)| t * x).sum();
            peak = peak.max(value.abs());
        }
        peak
    }
}

/// The true peak of a stereo signal: 4 times oversampled peaks of both channels.
///
/// The limiter uses it to keep the true peak under its ceiling. The
/// interpolated values belong to the samples [`TRUE_PEAK_DELAY`] frames
/// before the newest sample.
#[derive(Debug, Clone)]
pub(crate) struct StereoTruePeak {
    peaks: [TruePeak; 2],
    phases: [[f32; PHASE_TAPS]; OVERSAMPLING],
}

/// The delay in frames of the peaks of [`StereoTruePeak`]: the half length
/// of the interpolation filter.
pub(crate) const TRUE_PEAK_DELAY: usize = PHASE_TAPS / 2;

impl StereoTruePeak {
    /// Make a detector with an empty history.
    pub(crate) fn new() -> Self {
        Self {
            peaks: [TruePeak::new(); 2],
            phases: interpolation_phases(),
        }
    }

    /// Give the largest true peak of both channels around the newest frames.
    pub(crate) fn process(&mut self, left: f32, right: f32) -> f32 {
        let left = self.peaks[0].process(left, &self.phases);
        left.max(self.peaks[1].process(right, &self.phases))
    }

    /// Give the largest interpolated value of both channels, about
    /// [`TRUE_PEAK_DELAY`] frames before the newest frame. The newest samples
    /// themselves do not count.
    fn interpolate(&mut self, left: f32, right: f32) -> f32 {
        let left = self.peaks[0].interpolate(left, &self.phases);
        left.max(self.peaks[1].interpolate(right, &self.phases))
    }

    /// Forget the history.
    pub(crate) fn reset(&mut self) {
        self.peaks = [TruePeak::new(); 2];
    }
}

/// Give the true peak of each part of `window` frames of a stereo signal, as
/// a linear gain. The last part can be shorter. For the analysis of a
/// rendered file: it allocates.
pub fn true_peak_windows(left: &[f32], right: &[f32], window: usize) -> Vec<f32> {
    let window = window.max(1);
    let frames = left.len().min(right.len());
    let mut detector = StereoTruePeak::new();
    let mut peaks = vec![0.0_f32; frames.div_ceil(window)];
    // The detector gives the peak of the frames TRUE_PEAK_DELAY before the
    // newest frame: run it that far after the end.
    for i in 0..frames + TRUE_PEAK_DELAY {
        let (l, r) = if i < frames {
            (left[i], right[i])
        } else {
            (0.0, 0.0)
        };
        // The samples count at their own frame, the values between them
        // at the frame of the middle of the filter.
        if let Some(slot) = peaks.get_mut(i / window) {
            *slot = slot.max(l.abs().max(r.abs()));
        }
        let between = detector.interpolate(l, r);
        // An impulse gives its two largest values 5 and 6 frames later.
        if let Some(at) = i.checked_sub(TRUE_PEAK_DELAY - 1)
            && let Some(slot) = peaks.get_mut(at / window)
        {
            *slot = slot.max(between);
        }
    }
    peaks
}

/// Give the polyphase taps of the 4 times interpolation filter: a windowed
/// sinc low-pass at the base Nyquist frequency, with a gain of 4.
fn interpolation_phases() -> [[f32; PHASE_TAPS]; OVERSAMPLING] {
    let mut phases = [[0.0; PHASE_TAPS]; OVERSAMPLING];
    let center = (TAPS - 1) as f64 / 2.0;
    // A little below the base Nyquist frequency, so 20 kHz at 44.1 kHz passes.
    let cutoff = 0.5 / OVERSAMPLING as f64 * 0.98;
    for n in 0..TAPS {
        let t = n as f64 - center;
        let sinc = if t == 0.0 {
            2.0 * cutoff
        } else {
            (2.0 * PI * cutoff * t).sin() / (PI * t)
        };
        // A Blackman-Harris window.
        let w = 2.0 * PI * n as f64 / (TAPS - 1) as f64;
        let window =
            0.358_75 - 0.488_29 * w.cos() + 0.141_28 * (2.0 * w).cos() - 0.011_68 * (3.0 * w).cos();
        phases[n % OVERSAMPLING][n / OVERSAMPLING] = (sinc * window * OVERSAMPLING as f64) as f32;
    }
    phases
}

/// Give the loudness of a block power.
fn loudness_of(power: f64) -> f64 {
    -0.691 + 10.0 * power.max(1e-20).log10()
}

/// A loudness meter for a stereo signal. See the module documentation.
#[derive(Debug, Clone)]
pub struct LoudnessMeter {
    filters: [[Biquad; 2]; 2],
    peaks: [TruePeak; 2],
    phases: [[f32; PHASE_TAPS]; OVERSAMPLING],
    /// The most that an interpolated value can be over the highest sample.
    overshoot: f32,
    /// The frames of one step.
    step_frames: usize,
    /// The frames and the weighted energy of the current step.
    frames: usize,
    energy: f64,
    /// The energy of the last steps, newest at `step`.
    steps: [f64; SHORT_TERM_STEPS],
    step: usize,
    /// The number of complete steps since the reset, at most [`SHORT_TERM_STEPS`].
    filled: usize,
    momentary_blocks: Histogram,
    short_term_blocks: Histogram,
    values: Loudness,
    /// The largest true peak as a linear gain.
    true_peak: f32,
}

impl LoudnessMeter {
    /// Make a meter for a sample rate in Hz.
    pub fn new(sample_rate: f32) -> Self {
        let [shelf, high_pass] = k_weighting_coefficients(f64::from(sample_rate));
        let stage = |coefficients| Biquad {
            coefficients,
            state: [0.0; 4],
        };
        let phases = interpolation_phases();
        // A little more than the exact value: the rounding of the sum must not count.
        let sum = |taps: &[f32; PHASE_TAPS]| taps.iter().map(|tap| tap.abs()).sum::<f32>();
        let overshoot = 1.001 * phases.iter().map(sum).fold(1.0, f32::max);
        Self {
            filters: [[stage(shelf), stage(high_pass)]; 2],
            peaks: [TruePeak::new(); 2],
            phases,
            overshoot,
            step_frames: ((f64::from(sample_rate) * STEP_SECONDS).round() as usize).max(1),
            frames: 0,
            energy: 0.0,
            steps: [0.0; SHORT_TERM_STEPS],
            step: 0,
            filled: 0,
            momentary_blocks: Histogram::new(),
            short_term_blocks: Histogram::new(),
            values: Loudness::default(),
            true_peak: 0.0,
        }
    }

    /// Measure a signal. Give the values at its end.
    pub fn measure(left: &[f32], right: &[f32], sample_rate: f32) -> Loudness {
        let mut meter = Self::new(sample_rate);
        for (l, r) in left.iter().zip(right) {
            meter.process(*l, *r);
        }
        meter.loudness()
    }

    /// Clear all values: the integrated loudness, the range and the true peak start again.
    pub fn reset(&mut self) {
        for channel in &mut self.filters {
            for stage in channel {
                stage.state = [0.0; 4];
            }
        }
        self.peaks = [TruePeak::new(); 2];
        self.frames = 0;
        self.energy = 0.0;
        self.steps = [0.0; SHORT_TERM_STEPS];
        self.step = 0;
        self.filled = 0;
        self.momentary_blocks.clear();
        self.short_term_blocks.clear();
        self.values = Loudness::default();
        self.true_peak = 0.0;
    }

    /// Measure stereo frames. The result is the same as [`LoudnessMeter::process`]
    /// for each frame: the frames of one step run in one loop with the energy in a register.
    pub fn process_block(&mut self, frames: &[(f32, f32)]) {
        let mut rest = frames;
        while !rest.is_empty() {
            let run = (self.step_frames - self.frames).clamp(1, rest.len());
            let (now, later) = rest.split_at(run);
            self.add_energy(now);
            for part in now.chunks(PEAK_PART) {
                self.add_peaks(part);
            }
            self.frames += run;
            if self.frames >= self.step_frames {
                self.end_step();
            }
            rest = later;
        }
    }

    /// Add the weighted energy of frames of one step.
    fn add_energy(&mut self, frames: &[(f32, f32)]) {
        let mut energy = self.energy;
        // Copies: the compiler keeps the states in registers.
        let [mut left, mut right] = self.filters;
        for frame in frames {
            for (stages, sample) in [(&mut left, frame.0), (&mut right, frame.1)] {
                let [shelf, high_pass] = stages;
                let weighted = high_pass.process(shelf.process(f64::from(sample)));
                energy += weighted * weighted;
            }
        }
        self.filters = [left, right];
        self.energy = energy;
    }

    /// Find the true peak of at most [`PEAK_PART`] frames. The values between the samples need
    /// much work: a part that cannot be over the highest peak so far goes without it.
    fn add_peaks(&mut self, frames: &[(f32, f32)]) {
        let highest = (frames.iter()).fold([0.0_f32; 2], |high, frame| {
            [high[0].max(frame.0.abs()), high[1].max(frame.1.abs())]
        });
        for (channel, now) in highest.into_iter().enumerate() {
            let state = &mut self.peaks[channel];
            let samples = frames.iter().map(|frame| [frame.0, frame.1][channel]);
            if now.max(state.highest()) * self.overshoot <= self.true_peak {
                samples.for_each(|sample| state.push(sample));
            } else {
                self.true_peak = samples.fold(self.true_peak, |peak, sample| {
                    peak.max(state.process(sample, &self.phases))
                });
            }
        }
    }

    /// Measure one stereo frame.
    pub fn process(&mut self, left: f32, right: f32) {
        for (channel, sample) in [left, right].into_iter().enumerate() {
            let [shelf, high_pass] = &mut self.filters[channel];
            let weighted = high_pass.process(shelf.process(f64::from(sample)));
            self.energy += weighted * weighted;
            let peak = self.peaks[channel].process(sample, &self.phases);
            self.true_peak = self.true_peak.max(peak);
        }
        self.frames += 1;
        if self.frames >= self.step_frames {
            self.end_step();
        }
    }

    /// Give the current values.
    pub fn loudness(&self) -> Loudness {
        Loudness {
            true_peak: gain_to_db(self.true_peak),
            ..self.values
        }
    }

    /// Close one step of 100 ms: update the windows and the histograms.
    fn end_step(&mut self) {
        self.step = (self.step + 1) % SHORT_TERM_STEPS;
        self.steps[self.step] = self.energy;
        self.filled = (self.filled + 1).min(SHORT_TERM_STEPS);
        self.values.steps = self.values.steps.saturating_add(1);
        self.frames = 0;
        self.energy = 0.0;
        if self.filled >= MOMENTARY_STEPS {
            let power = self.window_power(MOMENTARY_STEPS);
            self.momentary_blocks.add(power);
            self.values.momentary = loudness_value(power);
            if let Some(integrated) = self.momentary_blocks.gated_mean(10.0) {
                self.values.integrated = integrated as f32;
            }
        }
        if self.filled >= SHORT_TERM_STEPS {
            let power = self.window_power(SHORT_TERM_STEPS);
            self.short_term_blocks.add(power);
            self.values.short_term = loudness_value(power);
            self.values.range = self.short_term_blocks.range() as f32;
        }
    }

    /// Give the mean power of the last `steps` steps (the sum of the channels).
    fn window_power(&self, steps: usize) -> f64 {
        let total: f64 = (0..steps)
            .map(|back| self.steps[(self.step + SHORT_TERM_STEPS - back) % SHORT_TERM_STEPS])
            .sum();
        total / (steps * self.step_frames) as f64
    }
}

/// Give the loudness of a window power, with `-inf` at or below the absolute gate.
fn loudness_value(power: f64) -> f32 {
    let loudness = loudness_of(power);
    if loudness <= LOUDNESS_FLOOR {
        f32::NEG_INFINITY
    } else {
        loudness as f32
    }
}

/// Give a linear gain in dB, `-inf` for 0.
fn gain_to_db(gain: f32) -> f32 {
    if gain > 0.0 {
        20.0 * gain.log10()
    } else {
        f32::NEG_INFINITY
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    #[test]
    fn true_peak_windows_find_the_loud_part() {
        let rate = 48_000.0_f32;
        // A quiet sine, then a sine at a quarter of the rate with its samples
        // at +-0.5 and its true peak at 0.707, then silence.
        let mut left = vec![0.0_f32; 40_000];
        for (i, x) in left[..10_000].iter_mut().enumerate() {
            *x = 0.1 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate).sin();
        }
        for (i, x) in left[12_000..18_000].iter_mut().enumerate() {
            *x = 0.707 * (std::f32::consts::PI / 2.0 * i as f32 + std::f32::consts::PI / 4.0).sin();
        }
        let peaks = true_peak_windows(&left, &left, 10_000);
        assert_eq!(peaks.len(), 4);
        assert!((peaks[0] - 0.1).abs() < 0.01, "{peaks:?}");
        assert!((peaks[1] - 0.707).abs() < 0.02, "{peaks:?}");
        assert!(peaks[2] < 1e-6 && peaks[3] < 1e-6, "{peaks:?}");
    }
    use crate::analysis::integrated_loudness;

    const RATE: f32 = 48_000.0;

    fn sine(frequency: f32, db: f32, seconds: f32, phase: f32) -> Vec<f32> {
        let amplitude = 10f32.powf(db / 20.0);
        (0..(RATE * seconds) as usize)
            .map(|i| amplitude * (TAU * frequency * i as f32 / RATE + phase).sin())
            .collect()
    }

    #[test]
    fn a_stereo_sine_at_minus_23_dbfs_is_minus_23_lufs() {
        // EBU Tech 3341, test 1 and 2: 1 kHz in both channels.
        for db in [-23.0, -33.0, -20.0] {
            let signal = sine(1_000.0, db, 20.0, 0.0);
            let values = LoudnessMeter::measure(&signal, &signal, RATE);
            assert!((values.integrated - db).abs() < 0.1, "{db}: {values:?}");
            assert!((values.momentary - db).abs() < 0.1, "{db}: {values:?}");
            assert!((values.short_term - db).abs() < 0.1, "{db}: {values:?}");
            assert!(values.range < 0.2, "{values:?}");
        }
    }

    #[test]
    fn the_relative_gate_drops_the_quiet_part() {
        // EBU Tech 3341, test 3: -36, -23 and -36 dBFS for 10, 60 and 10 s give -23 LUFS.
        let signal: Vec<f32> = [(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)]
            .into_iter()
            .flat_map(|(db, seconds)| sine(1_000.0, db, seconds, 0.0))
            .collect();
        let values = LoudnessMeter::measure(&signal, &signal, RATE);
        assert!((values.integrated + 23.0).abs() < 0.1, "{values:?}");
    }

    #[test]
    fn the_meter_gives_the_offline_integrated_loudness() {
        // A signal with steps of level: the histogram matches the exact gate.
        let signal: Vec<f32> = [(-12.0, 3.0), (-30.0, 4.0), (-18.0, 5.0), (-50.0, 2.0)]
            .into_iter()
            .flat_map(|(db, seconds)| sine(440.0, db, seconds, 0.0))
            .collect();
        let right: Vec<f32> = signal.iter().map(|x| 0.5 * x).collect();
        let exact = integrated_loudness(&[&signal, &right], RATE) as f32;
        let values = LoudnessMeter::measure(&signal, &right, RATE);
        assert!(
            (values.integrated - exact).abs() < 0.1,
            "{exact} {values:?}"
        );
    }

    #[test]
    fn the_loudness_range_of_two_levels() {
        // EBU Tech 3342, test 1: -20 and -30 dBFS for 20 s each give an LRA of 10 LU.
        let signal: Vec<f32> = [(-20.0, 20.0), (-30.0, 20.0)]
            .into_iter()
            .flat_map(|(db, seconds)| sine(1_000.0, db, seconds, 0.0))
            .collect();
        let values = LoudnessMeter::measure(&signal, &signal, RATE);
        assert!((values.range - 10.0).abs() < 1.0, "{values:?}");
    }

    #[test]
    fn the_true_peak_finds_the_peak_between_the_samples() {
        // A sine at a quarter of the sample rate, 45 degrees off: each sample is at
        // 0.707 of the peak, so the sample peak is 3 dB low.
        let signal = sine(12_000.0, -6.0, 1.0, std::f32::consts::FRAC_PI_4);
        let sample_peak = gain_to_db(signal.iter().fold(0.0, |p: f32, x| p.max(x.abs())));
        let values = LoudnessMeter::measure(&signal, &signal, RATE);
        assert!((sample_peak + 9.0).abs() < 0.1, "{sample_peak}");
        assert!((values.true_peak + 6.0).abs() < 0.5, "{values:?}");
        // A low sine: the true peak is the sample peak.
        let low = sine(997.0, -1.0, 1.0, 0.0);
        let values = LoudnessMeter::measure(&low, &low, RATE);
        assert!((values.true_peak + 1.0).abs() < 0.1, "{values:?}");
    }

    /// Give noise with loud and quiet parts: the true peak goes up at some places only.
    fn hits(frames: usize) -> Vec<(f32, f32)> {
        let mut noise = crate::effects::testing::Noise(3);
        let mut frame = |n: usize| {
            let level = 0.9 * (-((n % 24_000) as f32) / 3_000.0).exp();
            let grow = 0.3 + n as f32 / frames as f32;
            (noise.next() * level * grow, noise.next() * level)
        };
        (0..frames).map(&mut frame).collect()
    }

    /// The meter does not calculate the values between the samples where they cannot be the
    /// highest ones: the result is the same bit for bit.
    #[test]
    fn a_block_finds_the_true_peak_of_all_frames() {
        let sound = hits(200_000);
        let (mut by_frame, mut by_block) = (LoudnessMeter::new(RATE), LoudnessMeter::new(RATE));
        let mut rest = &sound[..];
        for size in [32, 96, 240, 441, 1, 7, 256].into_iter().cycle() {
            let (now, later) = rest.split_at(size.min(rest.len()));
            now.iter().for_each(|f| by_frame.process(f.0, f.1));
            by_block.process_block(now);
            assert_eq!(by_frame.loudness(), by_block.loudness());
            rest = later;
            if rest.is_empty() {
                break;
            }
        }
        assert!(by_block.loudness().true_peak > -3.0);
    }

    /// The time of a block of 256 frames. It is ignored: the time depends on the computer. Run
    /// it in a release build.
    #[test]
    #[ignore = "timing"]
    fn block_times() {
        let sound = hits(20_000 * 256);
        type Run<'a> = &'a dyn Fn(&mut LoudnessMeter, &[(f32, f32)]);
        let print = |name: &str, run: Run<'_>| {
            let mut meter = LoudnessMeter::new(RATE);
            let mut times: Vec<f64> = (sound.chunks(256))
                .map(|block| {
                    let start = std::time::Instant::now();
                    run(&mut meter, std::hint::black_box(block));
                    start.elapsed().as_secs_f64() * 1e6
                })
                .collect();
            times.sort_by(f64::total_cmp);
            let [a, b, c] = [0.5, 0.99, 0.999].map(|p| times[(p * times.len() as f64) as usize]);
            println!("{name}: {a:.2} / {b:.2} / {c:.2} us");
        };
        print("each value, as before version 52", &|meter, block| {
            meter.add_energy(block);
            let mut peak = meter.true_peak;
            for frame in block {
                for (channel, sample) in [frame.0, frame.1].into_iter().enumerate() {
                    peak = peak.max(meter.peaks[channel].process(sample, &meter.phases));
                }
            }
            meter.true_peak = peak;
            meter.frames += block.len();
            if meter.frames >= meter.step_frames {
                meter.end_step();
            }
        });
        print("now", &|meter, block| meter.process_block(block));
    }

    #[test]
    fn a_block_gives_the_values_of_frame_by_frame() {
        let left = sine(1_000.0, -20.0, 1.3, 0.0);
        let right = sine(3_000.0, -14.0, 1.3, 0.2);
        let mut by_frame = LoudnessMeter::new(RATE);
        let mut by_block = LoudnessMeter::new(RATE);
        let frames: Vec<(f32, f32)> = left.iter().copied().zip(right.iter().copied()).collect();
        for (l, r) in &frames {
            by_frame.process(*l, *r);
        }
        // Blocks of an odd length cross the 100 ms steps.
        for part in frames.chunks(333) {
            by_block.process_block(part);
        }
        assert_eq!(by_block.loudness(), by_frame.loudness());
    }

    #[test]
    fn silence_and_reset_give_no_values() {
        let silence = vec![0.0; 48_000 * 4];
        let mut meter = LoudnessMeter::new(RATE);
        for x in &silence {
            meter.process(*x, *x);
        }
        let silent = |steps| Loudness {
            steps,
            ..Loudness::default()
        };
        assert_eq!(meter.loudness(), silent(40));
        let signal = sine(1_000.0, -23.0, 4.0, 0.0);
        for x in &signal {
            meter.process(*x, *x);
        }
        assert!(meter.loudness().integrated.is_finite());
        meter.reset();
        assert_eq!(meter.loudness(), Loudness::default());
    }

    #[test]
    fn the_meter_works_at_44100_hz() {
        let rate = 44_100.0;
        let signal: Vec<f32> = (0..(rate as usize * 10))
            .map(|i| 10f32.powf(-23.0 / 20.0) * (TAU * 1_000.0 * i as f32 / rate).sin())
            .collect();
        let values = LoudnessMeter::measure(&signal, &signal, rate);
        assert!((values.integrated + 23.0).abs() < 0.1, "{values:?}");
    }
}
