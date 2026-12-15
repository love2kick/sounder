//! A radix-2 fast Fourier transform with a table of twiddle factors.
//!
//! The spectrum display, the phase vocoder of the warp and the onset
//! detection use it. [`Fft::new`] allocates: make it outside the audio thread.

use std::f32::consts::PI;

/// An FFT of one size. See the module documentation.
#[derive(Debug, Clone)]
pub struct Fft {
    size: usize,
    /// `cos` and `sin` of `-2 pi k / size` for `k` in `0..size / 2`.
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    /// Make an FFT of `size` points.
    ///
    /// # Panics
    ///
    /// Panics if `size` is not a power of two.
    pub fn new(size: usize) -> Self {
        assert!(
            size.is_power_of_two(),
            "the FFT size must be a power of two"
        );
        let (sin, cos) = (0..size / 2)
            .map(|k| (-2.0 * PI * k as f32 / size as f32).sin_cos())
            .unzip();
        Self { size, cos, sin }
    }

    /// The number of points.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Calculate the discrete Fourier transform of `re` + j `im` in place.
    ///
    /// Both slices must have [`Fft::size`] values.
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        self.transform(re, im, 1.0);
    }

    /// Calculate the inverse transform in place, with the `1 / size` scale.
    pub fn inverse(&self, re: &mut [f32], im: &mut [f32]) {
        self.transform(re, im, -1.0);
        let scale = 1.0 / self.size as f32;
        re.iter_mut().chain(im.iter_mut()).for_each(|v| *v *= scale);
    }

    fn transform(&self, re: &mut [f32], im: &mut [f32], sign: f32) {
        let n = self.size;
        debug_assert!(re.len() == n && im.len() == n);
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
            let stride = n / length;
            for start in (0..n).step_by(length) {
                for k in 0..length / 2 {
                    let (cos, sin) = (self.cos[k * stride], sign * self.sin[k * stride]);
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
}

/// Give the periodic Hann window of `size` points.
pub fn hann(size: usize) -> Vec<f32> {
    (0..size)
        .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / size as f32).cos())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impulse_gives_flat_spectrum() {
        let fft = Fft::new(8);
        let mut re = vec![0.0; 8];
        let mut im = vec![0.0; 8];
        re[0] = 1.0;
        fft.forward(&mut re, &mut im);
        assert!(re.iter().all(|v| (v - 1.0).abs() < 1e-6));
        assert!(im.iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn sine_shows_at_its_bin_and_inverse_gives_it_back() {
        let fft = Fft::new(64);
        let signal: Vec<f32> = (0..64)
            .map(|n| (2.0 * PI * 5.0 * n as f32 / 64.0).cos())
            .collect();
        let mut re = signal.clone();
        let mut im = vec![0.0; 64];
        fft.forward(&mut re, &mut im);
        assert!((re[5] - 32.0).abs() < 1e-3 && (re[59] - 32.0).abs() < 1e-3);
        assert!(re[4].abs() < 1e-3);
        fft.inverse(&mut re, &mut im);
        assert!(re.iter().zip(&signal).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
