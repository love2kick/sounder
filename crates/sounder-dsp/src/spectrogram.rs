//! Spectrograms with a log frequency axis from 20 Hz to 20 kHz.
//!
//! The hearing tools of the MCP server and the pad pictures of the window use
//! the same rows ([`LogRows`]) and the same 0 dB ([`full_scale_db`]).

use crate::fft::{Fft, hann};

/// The lowest frequency of the axis in Hz.
pub const LOW_HZ: f64 = 20.0;

/// The highest frequency of the axis in Hz.
pub const HIGH_HZ: f64 = 20_000.0;

/// Give the frequency in Hz at the place `v` of the axis, from 0 (low) to 1 (high).
pub fn hz_at(v: f64) -> f64 {
    LOW_HZ * (HIGH_HZ / LOW_HZ).powf(v)
}

/// Give the place of a frequency in Hz on the axis, from 0 (low) to 1 (high).
pub fn place_of(hz: f64) -> f64 {
    (hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln()
}

/// The level in dB of the power of a full-scale sine in the loudest bin of
/// a Hann frame of `size` samples: the 0 dB of the color scales.
pub fn full_scale_db(size: usize) -> f32 {
    10.0 * ((size * size) as f32 / 16.0).log10()
}

/// The rows of a log frequency axis for the bins of one FFT size.
///
/// A row shows the mean power of its FFT bins. A low row with no bin of its
/// own takes the power between its two nearest bins.
#[derive(Debug, Clone)]
pub struct LogRows {
    /// The row of each FFT bin, or `None` outside the axis.
    row_of: Vec<Option<usize>>,
    /// The number of bins of each row.
    count: Vec<usize>,
    /// The lower bin and the weight of the upper bin of each row without a bin.
    between: Vec<Option<(usize, f32)>>,
}

impl LogRows {
    /// Make `rows` rows for an FFT of `size` points at a sample rate in Hz.
    pub fn new(rate: f64, size: usize, rows: usize) -> Self {
        let bin_hz = rate / size as f64;
        let half = size / 2;
        let row_of: Vec<Option<usize>> = (0..half)
            .map(|k| {
                let f = k as f64 * bin_hz;
                (LOW_HZ..HIGH_HZ)
                    .contains(&f)
                    .then(|| ((place_of(f) * rows as f64) as usize).min(rows - 1))
            })
            .collect();
        let mut count = vec![0; rows];
        for row in row_of.iter().flatten() {
            count[*row] += 1;
        }
        let between = (0..rows)
            .map(|row| {
                (count[row] == 0).then(|| {
                    let position = hz_at((row as f64 + 0.5) / rows as f64) / bin_hz;
                    let k = (position.floor() as usize).clamp(1, half - 2);
                    (k, (position - k as f64).clamp(0.0, 1.0) as f32)
                })
            })
            .collect();
        Self {
            row_of,
            count,
            between,
        }
    }

    /// Write the power of each row to `out`. `power` has the power of the FFT
    /// bins from 0 to half of the FFT size.
    pub fn fill(&self, power: &[f32], out: &mut [f32]) {
        out.fill(0.0);
        for (row, power) in self.row_of.iter().zip(power) {
            if let Some(row) = row {
                out[*row] += power;
            }
        }
        for (row, value) in out.iter_mut().enumerate() {
            match self.between[row] {
                Some((k, w)) => *value = power[k] * (1.0 - w) + power[k + 1] * w,
                None => *value /= self.count[row] as f32,
            }
        }
    }
}

/// The FFT size of a [`Spectrogram`]: short enough to show the attack of a drum.
const FFT_SIZE: usize = 2_048;

/// The level of silence in a [`Spectrogram`] in dB.
pub const FLOOR_DB: f32 = -160.0;

/// The levels of a sound over time and frequency.
#[derive(Debug, Clone, PartialEq)]
pub struct Spectrogram {
    /// The number of columns: the time goes to the right.
    pub columns: usize,
    /// The number of rows: row 0 is the lowest frequency.
    pub rows: usize,
    /// The levels in dB, column after column. A full-scale sine is 0 dB.
    pub levels: Vec<f32>,
}

impl Spectrogram {
    /// Make the spectrogram of the first `frames` frames of a stereo signal.
    ///
    /// The frames after the end of the signal are silence. The power is the
    /// mean of both channels, so a sound with opposite channels shows too.
    pub fn new(
        (left, right): (&[f32], &[f32]),
        rate: f64,
        frames: usize,
        (columns, rows): (usize, usize),
    ) -> Self {
        let (fft, window) = (Fft::new(FFT_SIZE), hann(FFT_SIZE));
        let axis = LogRows::new(rate, FFT_SIZE, rows);
        let half = FFT_SIZE / 2;
        let top = full_scale_db(FFT_SIZE);
        let (mut re, mut im) = (vec![0.0; FFT_SIZE], vec![0.0; FFT_SIZE]);
        let mut power = vec![0.0; half];
        let mut row_power = vec![0.0; rows];
        let mut levels = Vec::with_capacity(columns * rows);
        for column in 0..columns {
            let center = (column as f64 + 0.5) / columns as f64 * frames as f64;
            let start = center as i64 - half as i64;
            for (i, w) in window.iter().enumerate() {
                let at = usize::try_from(start + i as i64).ok();
                let read = |side: &[f32]| at.and_then(|at| side.get(at)).copied().unwrap_or(0.0);
                re[i] = read(left) * w;
                im[i] = read(right) * w;
            }
            fft.forward(&mut re, &mut im);
            // One transform has both real signals: the bins `k` and `-k`
            // together have twice the sum of the two powers.
            for (k, power) in power.iter_mut().enumerate() {
                let mirror = (FFT_SIZE - k) % FFT_SIZE;
                let sum = re[k] * re[k]
                    + im[k] * im[k]
                    + re[mirror] * re[mirror]
                    + im[mirror] * im[mirror];
                *power = sum / 4.0;
            }
            axis.fill(&power, &mut row_power);
            levels.extend(
                row_power
                    .iter()
                    .map(|p| (10.0 * p.max(1e-30).log10() - top).max(FLOOR_DB)),
            );
        }
        Self {
            columns,
            rows,
            levels,
        }
    }

    /// The level in dB at a column and a row.
    pub fn level(&self, column: usize, row: usize) -> f32 {
        self.levels
            .get(column * self.rows + row)
            .copied()
            .unwrap_or(FLOOR_DB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn sine(hz: f64, gain: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| gain * (std::f64::consts::TAU * hz * n as f64 / RATE).sin() as f32)
            .collect()
    }

    /// Give the loudest row of a column and its level.
    fn loudest(picture: &Spectrogram, column: usize) -> (usize, f32) {
        (0..picture.rows)
            .map(|row| (row, picture.level(column, row)))
            .fold(
                (0, FLOOR_DB),
                |best, next| {
                    if next.1 > best.1 { next } else { best }
                },
            )
    }

    #[test]
    fn the_axis_goes_from_20_hz_to_20_khz() {
        assert!((hz_at(0.0) - LOW_HZ).abs() < 1e-9);
        assert!((hz_at(1.0) - HIGH_HZ).abs() < 1e-6);
        assert!((place_of(hz_at(0.37)) - 0.37).abs() < 1e-9);
    }

    #[test]
    fn a_sine_lights_its_row_with_its_level() {
        let samples = sine(1_000.0, 0.5, 48_000);
        let picture = Spectrogram::new((&samples, &samples), RATE, 48_000, (20, 96));
        let (row, level) = loudest(&picture, 10);
        assert_eq!(row, (place_of(1_000.0) * 96.0) as usize);
        // A row is the mean of its bins, so it can be below the -6 dB of the sine.
        assert!((-12.0..=-5.9).contains(&level), "{level}");
    }

    #[test]
    fn the_sound_shows_at_its_time_and_silence_is_the_floor() {
        let mut samples = vec![0.0; 24_000];
        samples.extend(sine(440.0, 1.0, 24_000));
        let silent = vec![0.0; samples.len()];
        // Only the left channel: it shows too.
        let picture = Spectrogram::new((&samples, &silent), RATE, 48_000, (10, 48));
        assert_eq!(loudest(&picture, 1).1, FLOOR_DB);
        assert!(loudest(&picture, 7).1 > -12.0);
        // Columns after the end of the signal are silence.
        let long = Spectrogram::new((&samples, &silent), RATE, 96_000, (10, 48));
        assert_eq!(loudest(&long, 8).1, FLOOR_DB);
    }

    #[test]
    fn opposite_channels_do_not_cancel() {
        let left = sine(440.0, 1.0, 48_000);
        let right: Vec<f32> = left.iter().map(|x| -x).collect();
        let picture = Spectrogram::new((&left, &right), RATE, 48_000, (4, 48));
        assert!(loudest(&picture, 2).1 > -12.0);
    }

    #[test]
    fn a_row_without_a_bin_takes_the_power_between_its_neighbors() {
        let rows = LogRows::new(RATE, 2_048, 96);
        let mut out = vec![0.0; 96];
        rows.fill(&vec![2.0; 1_024], &mut out);
        assert!(out.iter().all(|p| (p - 2.0).abs() < 1e-5), "{out:?}");
    }
}
