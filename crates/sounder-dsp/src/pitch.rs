//! The pitch of one note for a tuner: exact to a part of a cent, down to the lowest string of a
//! bass with 5 strings.
//!
//! It is the method of [`crate::analysis::detect_pitch`] (YIN) on a signal with a lower sample
//! rate, so a long signal costs little. The result then goes to more and more periods of the full
//! signal: an error over many periods is small for one period.

use crate::analysis::rms;

/// The lowest pitch that [`PitchFinder`] finds in Hz: under the lowest string of a bass with 5
/// strings (31 Hz).
pub const LOWEST_HZ: f32 = 27.0;

/// The seconds of a signal for one pitch: a little more than two periods of [`LOWEST_HZ`].
const SECONDS: f32 = 0.085;

/// The highest sample rate for the first search in Hz.
const SEARCH_RATE: f32 = 30_000.0;

/// The level under which a signal is silence (-80 dB).
const SILENCE: f32 = 1e-4;

/// The part of a signal at its end that must not be silence is 1 / `END_PART`.
const END_PART: usize = 8;

/// The normalized difference under which a signal repeats itself.
const THRESHOLD: f32 = 0.15;

/// The periods in samples of the low rate that can be two periods of a high note: its own period
/// can be in the middle between two samples.
const SHORT: f32 = 40.0;

/// The part of the difference of two different signals under which a high note has a period.
const SAME: f32 = 0.03;

/// The lags on each side of an expected one.
const AROUND: usize = 3;

/// The numbers that the processor adds at the same time.
const LANES: usize = 8;

/// The search for the pitch of a signal with its memory.
#[derive(Debug, Clone)]
pub struct PitchFinder {
    rate: f32,
    /// How often the first search halves the sample rate.
    halvings: u32,
    low: Vec<f32>,
    differences: Vec<f32>,
}

impl PitchFinder {
    /// Make a finder for a sample rate in Hz.
    pub fn new(rate: f32) -> Self {
        let mut halvings = 0;
        while rate / 2.0_f32.powi(halvings as i32) > SEARCH_RATE {
            halvings += 1;
        }
        Self {
            rate,
            halvings,
            low: Vec::new(),
            differences: Vec::new(),
        }
    }

    /// The sample rate in Hz.
    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// The number of samples that [`Self::find`] needs.
    pub fn frames(&self) -> usize {
        (SECONDS * self.rate) as usize
    }

    /// Give the pitch in Hz of a signal with one note, or `None` for noise, a chord, silence, a note
    /// that stopped or a signal that is too short.
    pub fn find(&mut self, signal: &[f32]) -> Option<f32> {
        // A note that stopped in the signal has a wrong period: the end is silence.
        let end = &signal[signal.len() - signal.len() / END_PART..];
        if signal.len() < self.frames() || rms(signal) < SILENCE || rms(end) < SILENCE {
            return None;
        }
        self.low.clear();
        self.low.extend_from_slice(signal);
        for _ in 0..self.halvings {
            halve(&mut self.low);
        }
        let factor = (1 << self.halvings) as f32;
        let mut period = self.search(self.rate / factor)? * factor;
        if period < SHORT * factor && is_period(signal, period / 2.0) {
            period /= 2.0;
        }
        self.sharpen(signal, period)
            .map(|period| self.rate / period)
    }

    /// Give the period of the signal with the low rate in its samples.
    fn search(&mut self, rate: f32) -> Option<f32> {
        let longest = ((rate / LOWEST_HZ) as usize).min(self.low.len() / 2);
        let window = self.low.len() - longest;
        self.differences.clear();
        self.differences.push(1.0);
        let mut sum = 0.0;
        for lag in 1..=longest {
            let value = difference(&self.low, lag, window);
            sum += value;
            // The mean of all shorter lags is 1.
            let normalized = if sum > 0.0 {
                value * lag as f32 / sum
            } else {
                1.0
            };
            self.differences.push(normalized);
        }
        let values = &self.differences;
        let mut lag = (2..longest).find(|lag| values[*lag] < THRESHOLD)?;
        while lag + 1 < longest && values[lag + 1] < values[lag] {
            lag += 1;
        }
        let around = [values[lag - 1], values[lag], values[lag + 1]];
        Some(lag as f32 + lowest_place(around))
    }

    /// Give the period with a small error: look at 1, 2, 4 and more periods together.
    fn sharpen(&self, signal: &[f32], mut period: f32) -> Option<f32> {
        let longest = signal.len() / 2;
        let window = signal.len() - longest - AROUND - 1;
        let mut count = 1;
        loop {
            let place = (period * count as f32).round() as usize;
            if place + AROUND + 1 > longest || place <= AROUND + 1 {
                break;
            }
            let values: [f32; 2 * AROUND + 1] =
                std::array::from_fn(|n| difference(signal, place + n - AROUND, window));
            let best = (1..2 * AROUND).min_by(|a, b| values[*a].total_cmp(&values[*b]))?;
            if values[best] > values[best - 1] || values[best] > values[best + 1] {
                // No minimum here: the note moves too fast.
                break;
            }
            let shift = lowest_place([values[best - 1], values[best], values[best + 1]]);
            period = ((place + best - AROUND) as f32 + shift) / count as f32;
            count *= 2;
        }
        (period > 0.0).then_some(period)
    }
}

/// Tell if a signal repeats itself after `period` samples.
fn is_period(signal: &[f32], period: f32) -> bool {
    let lag = period.round() as usize;
    let window = signal.len() / 2;
    let energy = |part: &[f32]| part.iter().map(|x| x * x).sum::<f32>();
    let most = energy(&signal[..window]) + energy(&signal[lag..lag + window]);
    lag > 1 && difference(signal, lag, window) < SAME * most
}

/// Give the sum of the squared differences of `window` samples to the ones `lag` later.
fn difference(signal: &[f32], lag: usize, window: usize) -> f32 {
    let (now, later) = (&signal[..window], &signal[lag..lag + window]);
    let mut sums = [0.0_f32; LANES];
    let ((a, a_rest), (b, b_rest)) = (now.as_chunks::<LANES>(), later.as_chunks::<LANES>());
    let rest = a_rest.iter().zip(b_rest);
    let rest: f32 = rest.map(|(a, b)| (a - b) * (a - b)).sum();
    for (a, b) in a.iter().zip(b) {
        for n in 0..LANES {
            sums[n] += (a[n] - b[n]) * (a[n] - b[n]);
        }
    }
    sums.iter().sum::<f32>() + rest
}

/// Give the place of the lowest point of a parabola through the values at -1, 0 and 1.
fn lowest_place([a, b, c]: [f32; 3]) -> f32 {
    let curve = a - 2.0 * b + c;
    if curve > 1e-12 {
        (0.5 * (a - c) / curve).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Halve the sample rate of a signal with a soft low-pass.
fn halve(signal: &mut Vec<f32>) {
    let half = signal.len() / 2;
    for n in 0..half {
        let next = signal[(2 * n + 2).min(signal.len() - 1)];
        // The places that it reads are not written yet.
        signal[n] = 0.25 * (signal[2 * n] + next) + 0.5 * signal[2 * n + 1];
    }
    signal.truncate(half);
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;
    use crate::effects::testing::Noise;

    /// Give a tone with the levels of its harmonics.
    fn tone(hz: f32, rate: f32, frames: usize, harmonics: &[f32]) -> Vec<f32> {
        (0..frames)
            .map(|n| (f64::from(hz) * n as f64 / f64::from(rate)).fract() as f32)
            .map(|phase| {
                let waves = harmonics.iter().enumerate();
                0.3 * waves
                    .map(|(n, level)| level * (TAU * phase * (n + 1) as f32).sin())
                    .sum::<f32>()
            })
            .collect()
    }

    #[test]
    fn notes_have_an_error_under_half_a_cent() {
        for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut finder = PitchFinder::new(rate);
            for hz in [
                30.87, 41.2, 55.0, 82.41, 110.0, 196.0, 329.63, 440.0, 1_046.5, 2_093.0,
            ] {
                for harmonics in [&[1.0][..], &[0.3, 1.0, 0.5, 0.2], &[1.0, 0.5, 0.33, 0.25]] {
                    let signal = tone(hz, rate, finder.frames(), harmonics);
                    let found = finder.find(&signal).unwrap_or_default();
                    let cents = 1_200.0 * (found / hz).log2();
                    assert!(cents.abs() < 0.5, "{hz} Hz at {rate}: {found}, {cents} ct");
                }
            }
        }
    }

    #[test]
    fn noise_silence_and_a_short_signal_have_no_pitch() {
        let mut finder = PitchFinder::new(48_000.0);
        let mut noise = Noise(9);
        let signal: Vec<f32> = (0..finder.frames()).map(|_| 0.3 * noise.next()).collect();
        assert_eq!(finder.find(&signal), None);
        assert_eq!(finder.find(&vec![0.0; finder.frames()]), None);
        assert_eq!(finder.find(&tone(440.0, 48_000.0, 100, &[1.0])), None);
    }

    /// A little noise on a string does not move the pitch by a cent.
    #[test]
    fn a_note_with_noise_stays_at_its_pitch() {
        let mut finder = PitchFinder::new(48_000.0);
        let mut noise = Noise(4);
        let mut signal = tone(82.41, 48_000.0, finder.frames(), &[0.7, 1.0, 0.4]);
        signal.iter_mut().for_each(|x| *x += 0.01 * noise.next());
        let cents = 1_200.0 * (finder.find(&signal).unwrap() / 82.41).log2();
        assert!(cents.abs() < 1.0, "{cents}");
    }

    /// The time of a search. It is ignored: the time depends on the computer.
    #[test]
    #[ignore = "timing"]
    fn search_times() {
        for (name, hz) in [("30.87 Hz", 30.87), ("440 Hz", 440.0)] {
            let mut finder = PitchFinder::new(48_000.0);
            let signal = tone(hz, 48_000.0, finder.frames(), &[1.0, 0.5, 0.3]);
            let run = |find: &mut dyn FnMut() -> Option<f32>| {
                let mut times: Vec<f64> = (0..1_000)
                    .map(|_| {
                        let start = std::time::Instant::now();
                        std::hint::black_box(find());
                        start.elapsed().as_secs_f64() * 1e6
                    })
                    .collect();
                times.sort_by(f64::total_cmp);
                (times[500], times[990])
            };
            let new = run(&mut || finder.find(&signal));
            let short = &signal[..2_048];
            let old = run(&mut || crate::analysis::detect_pitch(short, 48_000.0));
            println!("{name}: {new:.0?} us, as before version 52 {old:.0?} us");
        }
    }

    #[test]
    fn a_note_that_stopped_has_no_pitch() {
        let mut finder = PitchFinder::new(48_000.0);
        let frames = finder.frames();
        let mut signal = tone(110.0, 48_000.0, frames, &[0.4]);
        assert!(finder.find(&signal).is_some());
        signal[frames - frames / 4..].fill(0.0);
        assert_eq!(finder.find(&signal), None);
    }
}
