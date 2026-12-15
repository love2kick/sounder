//! A spectrum analyzer for the display behind the EQ and filter curves.
//!
//! The engine sends the output samples of one device. The UI thread keeps the
//! last [`FFT_SIZE`] samples, multiplies them with a Hann window and
//! calculates the level of each frequency with an FFT. A level goes up at
//! once and falls slowly, so the display is easy to read.

use std::f32::consts::PI;

/// The number of samples in one analysis. At 48 kHz one frequency band is 23 Hz wide.
pub const FFT_SIZE: usize = 2048;

/// The lowest level in dB. Silence shows this level.
pub const FLOOR_DB: f32 = -96.0;

/// The fall speed of a level in dB for each second.
const FALL_DB_PER_SECOND: f32 = 48.0;

/// The analyzer of one signal. See the module documentation.
#[derive(Debug, Clone)]
pub struct Spectrum {
    /// The last samples, oldest first after `next`.
    samples: Vec<f32>,
    /// The index in `samples` of the next sample to write.
    next: usize,
    window: Vec<f32>,
    /// The level of each frequency band in dB, from 0 Hz to the Nyquist frequency.
    levels: Vec<f32>,
}

impl Default for Spectrum {
    fn default() -> Self {
        let window = (0..FFT_SIZE)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / FFT_SIZE as f32).cos())
            .collect();
        Self {
            samples: vec![0.0; FFT_SIZE],
            next: 0,
            window,
            levels: vec![FLOOR_DB; FFT_SIZE / 2 + 1],
        }
    }
}

impl Spectrum {
    /// Add new samples. Only the last [`FFT_SIZE`] samples stay.
    pub fn push(&mut self, samples: &[f32]) {
        for &sample in samples {
            self.samples[self.next] = sample;
            self.next = (self.next + 1) % FFT_SIZE;
        }
    }

    /// Clear the samples and the levels.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Analyze the last samples. `seconds` is the time since the last update: the levels fall by it.
    pub fn update(&mut self, seconds: f32) {
        let mut re: Vec<f32> = (0..FFT_SIZE)
            .map(|n| self.samples[(self.next + n) % FFT_SIZE] * self.window[n])
            .collect();
        let mut im = vec![0.0; FFT_SIZE];
        fft(&mut re, &mut im);
        // The Hann window has the mean 0.5: a full-scale sine gives |X| = N / 4.
        let scale = 4.0 / FFT_SIZE as f32;
        let fall = FALL_DB_PER_SECOND * seconds.max(0.0);
        for (bin, level) in self.levels.iter_mut().enumerate() {
            let magnitude = (re[bin] * re[bin] + im[bin] * im[bin]).sqrt() * scale;
            let db = (20.0 * magnitude.max(1e-9).log10()).max(FLOOR_DB);
            *level = db.max(*level - fall);
        }
    }

    /// Give the level in dB at a frequency in Hz for a sample rate in Hz.
    ///
    /// The level is the highest band level from `hz` to `hz * width`, so a
    /// display with log frequencies shows all bands at high frequencies.
    pub fn level_at(&self, hz: f32, width: f32, rate: f32) -> f32 {
        let band = rate / FFT_SIZE as f32;
        let last = self.levels.len() - 1;
        let first = ((hz / band).round() as usize).min(last);
        let end = ((hz * width.max(1.0) / band).round() as usize).clamp(first, last);
        self.levels[first..=end]
            .iter()
            .copied()
            .fold(FLOOR_DB, f32::max)
    }
}

/// Calculate the discrete Fourier transform of `re` + j `im` in place (radix 2).
///
/// The length must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    // Put the samples in bit-reversed order.
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut length = 2;
    while length <= n {
        let angle = -2.0 * PI / length as f32;
        for start in (0..n).step_by(length) {
            for k in 0..length / 2 {
                let (sin, cos) = (angle * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + length / 2);
                let tre = re[b] * cos - im[b] * sin;
                let tim = re[b] * sin + im[b] * cos;
                re[b] = re[a] - tre;
                im[b] = im[a] - tim;
                re[a] += tre;
                im[a] += tim;
            }
        }
        length <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn fft_of_impulse_is_flat() {
        let mut re = vec![0.0; 8];
        let mut im = vec![0.0; 8];
        re[0] = 1.0;
        fft(&mut re, &mut im);
        assert!(re.iter().all(|v| (v - 1.0).abs() < 1e-6));
        assert!(im.iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn full_scale_sine_shows_zero_db_at_its_frequency() {
        let mut spectrum = Spectrum::default();
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|n| (2.0 * PI * 3_000.0 * n as f32 / RATE).sin())
            .collect();
        spectrum.push(&samples);
        spectrum.update(0.0);
        let peak = spectrum.level_at(3_000.0, 1.0, RATE);
        assert!(peak.abs() < 1.5, "{peak}");
        assert!(spectrum.level_at(300.0, 1.0, RATE) < -60.0);
        assert!(spectrum.level_at(12_000.0, 1.0, RATE) < -60.0);
    }

    #[test]
    fn levels_fall_slowly_after_silence() {
        let mut spectrum = Spectrum::default();
        let sine: Vec<f32> = (0..FFT_SIZE)
            .map(|n| (2.0 * PI * 1_000.0 * n as f32 / RATE).sin())
            .collect();
        spectrum.push(&sine);
        spectrum.update(0.0);
        spectrum.push(&vec![0.0; FFT_SIZE]);
        spectrum.update(0.5);
        let level = spectrum.level_at(1_000.0, 1.0, RATE);
        assert!((level + 24.0).abs() < 2.0, "{level}");
        spectrum.clear();
        assert_eq!(spectrum.level_at(1_000.0, 1.0, RATE), FLOOR_DB);
    }
}
